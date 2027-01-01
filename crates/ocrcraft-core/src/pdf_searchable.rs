use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use image::GenericImageView;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream, StringFormat};

use crate::ocr_winrt::{is_unspaced, turn_box, OcrWordBox};
use crate::pdf::{
    check_safe_path, read_image_dpi, SearchablePageInput, SearchablePdfReport, DEFAULT_FALLBACK_DPI,
};
use crate::CoreError;

fn encode_utf16be_hex(ch: char) -> String {
    let mut buf = [0u16; 2];
    let units = ch.encode_utf16(&mut buf);
    let mut out = String::with_capacity(units.len() * 4);
    for unit in units {
        use std::fmt::Write as _;
        let _ = write!(out, "{unit:04X}");
    }
    out
}

fn build_unicode_type0_font(
    doc: &mut Document,
    chars: &BTreeSet<char>,
) -> (ObjectId, BTreeMap<char, u16>) {
    let mut char_map = BTreeMap::new();
    let all_chars: Vec<char> = chars.iter().copied().collect();

    if all_chars.is_empty() {
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        return (font_id, char_map);
    }

    let mut cmap_entries: Vec<(u16, String)> = Vec::with_capacity(all_chars.len());
    for (idx, &ch) in all_chars.iter().take(65_534).enumerate() {
        let code = (idx + 1) as u16;
        char_map.insert(ch, code);
        cmap_entries.push((code, encode_utf16be_hex(ch)));
    }

    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );
    for block in cmap_entries.chunks(100) {
        use std::fmt::Write as _;
        let _ = writeln!(cmap, "{} beginbfchar", block.len());
        for (code, hex) in block {
            let _ = writeln!(cmap, "<{code:04X}> <{hex}>");
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end\n",
    );

    let to_unicode_id = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
    let descriptor_id = doc.add_object(dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => "OCRCraftInvisible",
        "Flags" => 4,
        "FontBBox" => vec![0.into(), (-200).into(), 1000.into(), 800.into()],
        "ItalicAngle" => 0,
        "Ascent" => 800,
        "Descent" => -200,
        "CapHeight" => 700,
        "StemV" => 80,
    });
    let descendant_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "CIDFontType2",
        "BaseFont" => "OCRCraftInvisible",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor_id,
        "DW" => 500,
    });
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => "OCRCraftInvisible",
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![descendant_id.into()],
        "ToUnicode" => to_unicode_id,
    });

    (font_id, char_map)
}

fn emit_unicode_text(
    ops: &mut Vec<Operation>,
    text: &str,
    font_size: f32,
    char_map: &BTreeMap<char, u16>,
) {
    let mut run_bytes: Vec<u8> = Vec::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if let Some(&code) = char_map.get(&ch) {
            run_bytes.extend_from_slice(&code.to_be_bytes());
        }
    }
    if !run_bytes.is_empty() {
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), font_size.into()],
        ));
        ops.push(Operation::new(
            "Tj",
            vec![Object::String(run_bytes, StringFormat::Hexadecimal)],
        ));
    }
}

/// Turn a picture clockwise.
pub(crate) fn turn_image(img: image::DynamicImage, degrees: u16) -> image::DynamicImage {
    match degrees {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    }
}

pub fn create_multipage_searchable_pdf(
    pages: &[SearchablePageInput],
    output_path: &str,
) -> Result<SearchablePdfReport, CoreError> {
    if pages.is_empty() {
        return Err(CoreError::InvalidParameter(
            "at least one page is required to build a searchable PDF".to_string(),
        ));
    }
    let out = check_safe_path(output_path)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::Processing(format!("failed creating output dir: {e}")))?;
        }
    }

    let mut distinct_chars: BTreeSet<char> = BTreeSet::new();
    for page in pages {
        if !page.words.is_empty() {
            distinct_chars.insert(' ');
            for word in &page.words {
                for ch in word.text.chars() {
                    if !ch.is_control() {
                        distinct_chars.insert(ch);
                    }
                }
            }
        } else if !page.fallback_text.trim().is_empty() {
            for ch in page.fallback_text.trim().chars() {
                if !ch.is_control() || ch == ' ' {
                    distinct_chars.insert(ch);
                }
            }
        }
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let (font_id, char_map) = build_unicode_type0_font(&mut doc, &distinct_chars);

    let mut page_ids: Vec<Object> = Vec::with_capacity(pages.len());
    let mut total_spans = 0usize;
    let mut first_w_pt = 0.0_f32;
    let mut first_h_pt = 0.0_f32;
    let mut any_bbox = false;
    let mut any_fallback = false;

    for (page_idx, page) in pages.iter().enumerate() {
        if !page.image_path.is_file() {
            return Err(CoreError::NotFound(format!(
                "image not found: {}",
                page.image_path.display()
            )));
        }
        let raw_bytes = std::fs::read(&page.image_path)
            .map_err(|e| CoreError::Processing(format!("failed to read image: {e}")))?;
        let (mut dpi_x, mut dpi_y) =
            read_image_dpi(&raw_bytes).unwrap_or((DEFAULT_FALLBACK_DPI, DEFAULT_FALLBACK_DPI));

        let img = image::load_from_memory(&raw_bytes)
            .map_err(|e| CoreError::Processing(format!("failed to decode image: {e}")))?;
        let given = (img.width() as f32, img.height() as f32);
        let img = turn_image(img, page.rotation);
        if page.rotation % 180 != 0 {
            (dpi_x, dpi_y) = (dpi_y, dpi_x);
        }
        let (w, h) = img.dimensions();
        let rgb = img.to_rgb8();

        let mut jpeg_buf = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_buf, 85);
        encoder
            .encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| CoreError::Processing(format!("jpeg encode failed: {e}")))?;

        let img_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => i64::from(w),
                "Height" => i64::from(h),
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
                "Length" => jpeg_buf.len() as i64,
            },
            jpeg_buf,
        );
        let img_id = doc.add_object(img_stream);

        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
            "XObject" => dictionary! { "Im0" => img_id },
        });

        let scale_x = 72.0 / dpi_x;
        let scale_y = 72.0 / dpi_y;
        let page_w_pt = w as f32 * scale_x;
        let page_h_pt = h as f32 * scale_y;
        if page_idx == 0 {
            first_w_pt = page_w_pt;
            first_h_pt = page_h_pt;
        }

        let mut ops = vec![
            Operation::new("q", vec![]),
            Operation::new(
                "cm",
                vec![
                    page_w_pt.into(),
                    0.into(),
                    0.into(),
                    page_h_pt.into(),
                    0.into(),
                    0.into(),
                ],
            ),
            Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
            Operation::new("Q", vec![]),
        ];

        if !page.words.is_empty() {
            any_bbox = true;
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new("BT", vec![]));
            ops.push(Operation::new("Tr", vec![3.into()]));
            let total = page.words.len();
            for (idx, word) in page.words.iter().enumerate() {
                let [x0, y0, _x1, y1] = turn_box(word.bbox, given, page.rotation);
                let box_h_pt = ((y1 - y0) * scale_y).clamp(4.0, 72.0);
                let pdf_x = (x0 * scale_x).clamp(0.0, page_w_pt);
                let pdf_y = (page_h_pt - y1 * scale_y).clamp(1.0, page_h_pt);
                ops.push(Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        pdf_x.into(),
                        pdf_y.into(),
                    ],
                ));
                let mut span = word.text.clone();
                // A space inside a Japanese word would hide it from a search.
                let unspaced = |c: Option<char>| c.is_some_and(is_unspaced);
                let next = page.words.get(idx + 1).and_then(|w| w.text.chars().next());
                let is_split_word = unspaced(span.chars().next_back()) && unspaced(next);
                if idx + 1 < total && !span.ends_with(' ') && !is_split_word {
                    span.push(' ');
                }
                emit_unicode_text(&mut ops, &span, box_h_pt * 0.85, &char_map);
            }
            ops.push(Operation::new("ET", vec![]));
            ops.push(Operation::new("Q", vec![]));
            total_spans += page.words.len();
        } else if !page.fallback_text.trim().is_empty() {
            any_fallback = true;
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new("BT", vec![]));
            ops.push(Operation::new("Tr", vec![3.into()]));
            ops.push(Operation::new(
                "Td",
                vec![12.into(), (page_h_pt - 20.0).max(10.0).into()],
            ));
            emit_unicode_text(&mut ops, page.fallback_text.trim(), 10.0, &char_map);
            ops.push(Operation::new("ET", vec![]));
            ops.push(Operation::new("Q", vec![]));
            total_spans += 1;
        }

        let content = Content { operations: ops };
        let content_bytes = content
            .encode()
            .map_err(|e| CoreError::Processing(format!("pdf content encode failed: {e}")))?;
        let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), page_w_pt.into(), page_h_pt.into()],
        });
        page_ids.push(page_id.into());
    }

    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids,
            "Count" => pages.len() as i64,
        }),
    );

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();

    let mut out_bytes = Cursor::new(Vec::new());
    doc.save_to(&mut out_bytes)
        .map_err(|e| CoreError::Processing(format!("pdf save failed: {e}")))?;
    std::fs::write(&out, out_bytes.into_inner())
        .map_err(|e| CoreError::Processing(format!("pdf write failed: {e}")))?;

    let alignment_mode = if any_bbox {
        "bbox_aligned"
    } else if any_fallback {
        "page_fallback"
    } else {
        "empty"
    };

    Ok(SearchablePdfReport {
        source_path: pages[0].image_path.to_string_lossy().into_owned(),
        output_path: out.to_string_lossy().into_owned(),
        page_count: pages.len(),
        aligned_spans: total_spans,
        alignment_mode: alignment_mode.to_string(),
        width_pt: first_w_pt,
        height_pt: first_h_pt,
        warnings: Vec::new(),
    })
}

pub fn create_searchable_pdf(
    image_path: &str,
    output_path: &str,
    words: &[OcrWordBox],
    fallback_text: &str,
) -> Result<SearchablePdfReport, CoreError> {
    let src = check_safe_path(image_path)?;
    if !src.exists() {
        return Err(CoreError::NotFound(format!(
            "image not found: {image_path}"
        )));
    }
    create_multipage_searchable_pdf(
        &[SearchablePageInput {
            image_path: src,
            words: words.to_vec(),
            fallback_text: fallback_text.to_string(),
            rotation: 0,
        }],
        output_path,
    )
}
