use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::PathBuf;

use image::GenericImageView;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};

use crate::ocr_winrt::{is_unspaced, turn_box, OcrWordBox};
use crate::CoreError;

/// Fallback DPI when an image carries neither PNG pHYs nor JPEG JFIF density metadata.
pub const DEFAULT_FALLBACK_DPI: f32 = 150.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfPageSummary {
    pub index: usize,
    pub rotation: i64,
    pub text_preview: String,
    pub char_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfInspectReport {
    pub source_path: String,
    pub page_count: usize,
    pub pages: Vec<PdfPageSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PdfPageOp {
    pub index: usize,
    #[serde(default)]
    pub rotation: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfTransformReport {
    pub source_path: String,
    pub output_path: String,
    pub input_pages: usize,
    pub output_pages: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PdfRedactionBox {
    pub page_index: usize,
    /// Normalized [x0, y0, x1, y1] in 0.0..=1.0 from top-left.
    pub rect: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfRedactReport {
    pub source_path: String,
    pub output_path: String,
    pub page_count: usize,
    pub redactions_applied: usize,
    pub raster_dpi: u32,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchablePdfReport {
    pub source_path: String,
    pub output_path: String,
    pub page_count: usize,
    pub aligned_spans: usize,
    pub alignment_mode: String,
    pub width_pt: f32,
    pub height_pt: f32,
    /// Pages without text, noise, pages that were turned.
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SearchablePageInput {
    pub image_path: PathBuf,
    /// Places in pixels of the picture as it is, before it is turned.
    pub words: Vec<OcrWordBox>,
    pub fallback_text: String,
    /// Turn the page clockwise by so many degrees: 0, 90, 180 or 270.
    pub rotation: u16,
}

fn check_safe_path(raw: &str) -> Result<PathBuf, CoreError> {
    Ok(PathBuf::from(crate::paths::plain_path(raw, "path")?))
}

pub(crate) fn read_image_dpi(raw: &[u8]) -> Option<(f32, f32)> {
    // PNG signature + pHYs chunk (pixels per meter when unit == 1).
    if raw.len() >= 8 && &raw[..8] == b"\x89PNG\r\n\x1a\n" {
        let mut pos = 8usize;
        while pos + 12 <= raw.len() {
            let chunk_len =
                u32::from_be_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
            let chunk_type = &raw[pos + 4..pos + 8];
            let data_start = pos + 8;
            let data_end = data_start.saturating_add(chunk_len);
            if data_end + 4 > raw.len() {
                break;
            }
            if chunk_type == b"pHYs" && chunk_len == 9 {
                let ppux = u32::from_be_bytes([
                    raw[data_start],
                    raw[data_start + 1],
                    raw[data_start + 2],
                    raw[data_start + 3],
                ]);
                let ppuy = u32::from_be_bytes([
                    raw[data_start + 4],
                    raw[data_start + 5],
                    raw[data_start + 6],
                    raw[data_start + 7],
                ]);
                let unit = raw[data_start + 8];
                if unit == 1 && ppux > 0 && ppuy > 0 {
                    let dpi_x = ppux as f32 * 0.0254;
                    let dpi_y = ppuy as f32 * 0.0254;
                    if (10.0..=2400.0).contains(&dpi_x) && (10.0..=2400.0).contains(&dpi_y) {
                        return Some((dpi_x, dpi_y));
                    }
                }
                break;
            }
            if chunk_type == b"IEND" {
                break;
            }
            pos = data_end + 4;
        }
        return None;
    }

    // JPEG SOI + JFIF APP0 density header.
    if raw.len() >= 4 && raw[0] == 0xFF && raw[1] == 0xD8 {
        let mut pos = 2usize;
        while pos + 4 <= raw.len() {
            if raw[pos] != 0xFF {
                break;
            }
            while pos < raw.len() && raw[pos] == 0xFF {
                pos += 1;
            }
            if pos >= raw.len() {
                break;
            }
            let marker = raw[pos];
            pos += 1;
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if pos + 2 > raw.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([raw[pos], raw[pos + 1]]) as usize;
            if seg_len < 2 || pos + seg_len > raw.len() {
                break;
            }
            let seg = &raw[pos + 2..pos + seg_len];
            if marker == 0xE0 && seg.len() >= 12 && &seg[..5] == b"JFIF\0" {
                let units = seg[7];
                let x_den = u16::from_be_bytes([seg[8], seg[9]]);
                let y_den = u16::from_be_bytes([seg[10], seg[11]]);
                if x_den > 0 && y_den > 0 {
                    let dpi = match units {
                        1 => Some((f32::from(x_den), f32::from(y_den))),
                        2 => Some((f32::from(x_den) * 2.54, f32::from(y_den) * 2.54)),
                        _ => None,
                    };
                    if let Some((dx, dy)) = dpi {
                        if (10.0..=2400.0).contains(&dx) && (10.0..=2400.0).contains(&dy) {
                            return Some((dx, dy));
                        }
                    }
                }
                break;
            }
            pos += seg_len;
        }
    }

    // TIFF header (II 42 = little-endian, MM 42 = big-endian) IFD0 tags 282/283/296.
    if raw.len() >= 8 {
        let is_le = &raw[..4] == b"II\x2A\x00";
        let is_be = &raw[..4] == b"MM\x00\x2A";
        if is_le || is_be {
            let r_u16 = |off: usize| -> Option<u16> {
                let b = raw.get(off..off + 2)?;
                Some(if is_le {
                    u16::from_le_bytes([b[0], b[1]])
                } else {
                    u16::from_be_bytes([b[0], b[1]])
                })
            };
            let r_u32 = |off: usize| -> Option<u32> {
                let b = raw.get(off..off + 4)?;
                Some(if is_le {
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                } else {
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
                })
            };
            let r_rat = |off: usize| -> Option<f32> {
                let num = r_u32(off)?;
                let den = r_u32(off + 4)?;
                if den == 0 {
                    None
                } else {
                    Some(num as f32 / den as f32)
                }
            };
            if let Some(ifd_off) = r_u32(4).map(|v| v as usize) {
                if let Some(count) = r_u16(ifd_off).map(usize::from) {
                    let mut x_res: Option<f32> = None;
                    let mut y_res: Option<f32> = None;
                    let mut unit: u16 = 2; // TIFF default: inch
                    for i in 0..count {
                        let e_off = ifd_off + 2 + i * 12;
                        let Some(tag) = r_u16(e_off) else { break };
                        let Some(typ) = r_u16(e_off + 2) else { break };
                        match tag {
                            282 if typ == 5 => {
                                if let Some(val_off) = r_u32(e_off + 8) {
                                    x_res = r_rat(val_off as usize);
                                }
                            }
                            283 if typ == 5 => {
                                if let Some(val_off) = r_u32(e_off + 8) {
                                    y_res = r_rat(val_off as usize);
                                }
                            }
                            296 if typ == 3 => {
                                if let Some(u) = r_u16(e_off + 8) {
                                    unit = u;
                                }
                            }
                            _ => {}
                        }
                    }
                    if let (Some(xr), Some(yr)) = (x_res, y_res) {
                        let mult = match unit {
                            2 => 1.0_f32,
                            3 => 2.54_f32,
                            _ => 0.0_f32,
                        };
                        let dx = xr * mult;
                        let dy = yr * mult;
                        if (10.0..=2400.0).contains(&dx) && (10.0..=2400.0).contains(&dy) {
                            return Some((dx, dy));
                        }
                    }
                }
            }
        }
    }

    None
}

pub(crate) fn read_file_dpi(path: &std::path::Path) -> Option<(f32, f32)> {
    let raw = std::fs::read(path).ok()?;
    read_image_dpi(&raw)
}

fn png_crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub(crate) fn save_png_preserving_dpi(
    img: &image::DynamicImage,
    out_path: &std::path::Path,
    dpi: Option<(f32, f32)>,
) -> Result<(), CoreError> {
    let rgba = img.to_rgba8();
    let mut raw = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut raw);
    use image::ImageEncoder as _;
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| CoreError::Processing(format!("png encode failed: {e}")))?;

    if let Some((dx, dy)) = dpi {
        if (10.0..=2400.0).contains(&dx)
            && (10.0..=2400.0).contains(&dy)
            && raw.len() > 33
            && &raw[..8] == b"\x89PNG\r\n\x1a\n"
        {
            let ppux = (dx / 0.0254).round().clamp(1.0, u32::MAX as f32) as u32;
            let ppuy = (dy / 0.0254).round().clamp(1.0, u32::MAX as f32) as u32;
            let mut chunk = Vec::with_capacity(21);
            chunk.extend_from_slice(&9u32.to_be_bytes());
            chunk.extend_from_slice(b"pHYs");
            chunk.extend_from_slice(&ppux.to_be_bytes());
            chunk.extend_from_slice(&ppuy.to_be_bytes());
            chunk.push(1u8); // unit = meters
            let crc = png_crc32(&chunk[4..]);
            chunk.extend_from_slice(&crc.to_be_bytes());

            let mut with_phys = Vec::with_capacity(raw.len() + chunk.len());
            with_phys.extend_from_slice(&raw[..33]);
            with_phys.extend_from_slice(&chunk);
            with_phys.extend_from_slice(&raw[33..]);
            raw = with_phys;
        }
    }

    std::fs::write(out_path, raw)
        .map_err(|e| CoreError::Processing(format!("failed saving png: {e}")))
}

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

pub fn inspect_pdf(path_str: &str) -> Result<PdfInspectReport, CoreError> {
    let src = check_safe_path(path_str)?;
    if !src.exists() {
        return Err(CoreError::NotFound(format!("pdf not found: {path_str}")));
    }
    let doc = Document::load(&src)
        .map_err(|e| CoreError::Processing(format!("failed to load pdf: {e}")))?;
    let pages_map = doc.get_pages();
    let mut pages = Vec::with_capacity(pages_map.len());

    for (idx, (&page_num, &page_id)) in pages_map.iter().enumerate() {
        let rotation = doc
            .get_dictionary(page_id)
            .ok()
            .and_then(|d| d.get(b"Rotate").ok())
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0);
        let text = doc
            .extract_text(&[page_num])
            .unwrap_or_default()
            .trim()
            .to_string();
        let preview: String = text.chars().take(120).collect();
        pages.push(PdfPageSummary {
            index: idx,
            rotation,
            char_count: text.len(),
            text_preview: preview,
        });
    }

    Ok(PdfInspectReport {
        source_path: src.to_string_lossy().into_owned(),
        page_count: pages.len(),
        pages,
    })
}

/// Page attributes that `page_id` takes from the branches above it instead of defining them itself.
fn inherited_page_attributes(doc: &Document, page_id: ObjectId) -> Vec<(&'static str, Object)> {
    let mut found: Vec<(&'static str, Object)> = Vec::new();
    let Ok(page) = doc.get_dictionary(page_id) else {
        return found;
    };
    let mut node = page;
    // The limit only guards against damaged files whose branches form a circle.
    for _ in 0..64 {
        let Ok(parent) = node
            .get(b"Parent")
            .and_then(Object::as_reference)
            .and_then(|id| doc.get_dictionary(id))
        else {
            break;
        };
        for key in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            if !page.has(key.as_bytes()) && !found.iter().any(|(k, _)| *k == key) {
                if let Ok(value) = parent.get(key.as_bytes()) {
                    found.push((key, value.clone()));
                }
            }
        }
        node = parent;
    }
    found
}

pub fn transform_pdf(
    path_str: &str,
    output_path: &str,
    plan: &[PdfPageOp],
) -> Result<PdfTransformReport, CoreError> {
    let src = check_safe_path(path_str)?;
    if !src.exists() {
        return Err(CoreError::NotFound(format!("pdf not found: {path_str}")));
    }
    let out = check_safe_path(output_path)?;
    if plan.is_empty() {
        return Err(CoreError::InvalidParameter(
            "transform plan must include at least one page".to_string(),
        ));
    }

    let mut doc = Document::load(&src)
        .map_err(|e| CoreError::Processing(format!("failed to load pdf: {e}")))?;
    let existing_pages: Vec<(u32, lopdf::ObjectId)> = doc.get_pages().into_iter().collect();
    let input_pages = existing_pages.len();

    if doc.is_encrypted() {
        return Err(CoreError::InvalidParameter(
            "this pdf is protected; remove the protection before changing its pages".to_string(),
        ));
    }
    let pages_root_id = doc
        .catalog()
        .and_then(|c| c.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|e| CoreError::Processing(format!("pdf missing Pages root: {e}")))?;

    // The new page list is flat, so every page must carry what it inherited from its branch.
    for &(_, page_id) in &existing_pages {
        let inherited = inherited_page_attributes(&doc, page_id);
        if let Ok(dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
            for (key, value) in inherited {
                dict.set(key, value);
            }
            dict.set("Parent", pages_root_id);
        }
    }

    let mut new_kids = Vec::new();
    for op in plan {
        let Some(&(_page_num, page_id)) = existing_pages.get(op.index) else {
            return Err(CoreError::InvalidParameter(format!(
                "page index {} is out of range (document has {} pages)",
                op.index, input_pages
            )));
        };
        if op.rotation % 360 != 0 {
            if let Ok(dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                let cur = dict
                    .get(b"Rotate")
                    .ok()
                    .and_then(|o| o.as_i64().ok())
                    .unwrap_or(0);
                dict.set("Rotate", (cur + op.rotation).rem_euclid(360));
            }
        }
        new_kids.push(Object::Reference(page_id));
    }

    if new_kids.is_empty() {
        return Err(CoreError::InvalidParameter(
            "no valid page indices in transform plan".to_string(),
        ));
    }

    let output_pages = new_kids.len();
    if let Ok(pages_dict) = doc
        .get_object_mut(pages_root_id)
        .and_then(Object::as_dict_mut)
    {
        pages_dict.set("Kids", Object::Array(new_kids));
        pages_dict.set("Count", output_pages as i64);
    }

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::Processing(format!("failed creating output dir: {e}")))?;
        }
    }
    // Bookmarks and links can still point at a dropped page and would keep its content in the file.
    for (index, (_, page_id)) in existing_pages.iter().enumerate() {
        if !plan.iter().any(|op| op.index == index) {
            doc.objects.remove(page_id);
        }
    }
    doc.prune_objects();
    doc.save(&out)
        .map_err(|e| CoreError::Processing(format!("failed saving transformed pdf: {e}")))?;

    Ok(PdfTransformReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: out.to_string_lossy().into_owned(),
        input_pages,
        output_pages,
    })
}

/// Pure-Rust PDF page renderer powered by `hayro`. Draws every page, or only the page with
/// index `only`, at `dpi` onto a white background and hands it to `each` with its index and
/// the page count. Nothing is written to disk. Returning `Ok(false)` stops early.
pub fn render_pdf_pages(
    pdf_path: &str,
    dpi: f32,
    only: Option<usize>,
    mut each: impl FnMut(usize, usize, image::RgbaImage) -> Result<bool, CoreError>,
) -> Result<(), CoreError> {
    let src = check_safe_path(pdf_path)?;
    if !src.is_file() {
        return Err(CoreError::NotFound(format!("pdf not found: {pdf_path}")));
    }
    let raw = std::fs::read(&src)
        .map_err(|e| CoreError::Processing(format!("failed to read pdf: {e}")))?;
    let pdf = hayro::hayro_syntax::Pdf::new(raw).map_err(|e| {
        CoreError::Processing(format!("failed to parse pdf for rasterization: {e:?}"))
    })?;
    let pages = pdf.pages();
    if pages.is_empty() {
        return Err(CoreError::Processing("pdf contains 0 pages".to_string()));
    }
    if only.is_some_and(|index| index >= pages.len()) {
        return Err(CoreError::InvalidParameter(format!(
            "page index out of range (document has {} pages)",
            pages.len()
        )));
    }

    let scale = (dpi / 72.0).clamp(0.5, 6.0);
    let cache = hayro::RenderCache::new();
    let interp = hayro::hayro_interpret::InterpreterSettings::default();
    let settings = hayro::RenderSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        ..Default::default()
    };

    for (idx, page) in pages.iter().enumerate() {
        if only.is_some_and(|index| index != idx) {
            continue;
        }
        let pixmap = hayro::render(page, &cache, &interp, &settings);
        let w = u32::from(pixmap.width());
        let h = u32::from(pixmap.height());
        let rgba_bytes: Vec<u8> = pixmap
            .take_unpremultiplied()
            .into_iter()
            .flat_map(|p| [p.r, p.g, p.b, p.a])
            .collect();
        let img = image::RgbaImage::from_raw(w, h, rgba_bytes)
            .ok_or_else(|| CoreError::Processing("hayro pixmap dimension mismatch".to_string()))?;
        if !each(idx, pages.len(), img)? {
            break;
        }
    }
    Ok(())
}

/// Render each page at `dpi` and write it as a PNG file into `out_dir`.
pub fn rasterize_pdf_pages(
    pdf_path: &str,
    dpi: f32,
    out_dir: &std::path::Path,
) -> Result<Vec<PathBuf>, CoreError> {
    let mut rendered = Vec::new();
    render_pdf_pages(pdf_path, dpi, None, |idx, _, img| {
        std::fs::create_dir_all(out_dir)
            .map_err(|e| CoreError::Processing(format!("failed creating raster dir: {e}")))?;
        let out_png = out_dir.join(format!("page_{:04}.png", idx + 1));
        save_png_preserving_dpi(
            &image::DynamicImage::ImageRgba8(img),
            &out_png,
            Some((dpi, dpi)),
        )?;
        rendered.push(out_png);
        Ok(true)
    })?;
    Ok(rendered)
}

/// A temporary folder that is deleted again whatever happens, as it can hold private pages.
#[derive(Debug)]
pub(crate) struct TempFolder(pub(crate) PathBuf);

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Irreversibly redact regions of a PDF by rasterizing pages at 150 DPI via `hayro`,
/// burning solid black pixels over each normalized `[x0, y0, x1, y1]` box, and writing
/// a fresh PDF with zero surviving hidden text underneath.
pub fn redact_pdf(
    path_str: &str,
    output_path: &str,
    redactions: &[PdfRedactionBox],
) -> Result<PdfRedactReport, CoreError> {
    let src = check_safe_path(path_str)?;
    if !src.is_file() {
        return Err(CoreError::NotFound(format!("pdf not found: {path_str}")));
    }
    if redactions.is_empty() {
        return Err(CoreError::InvalidParameter(
            "at least one redaction box is required".to_string(),
        ));
    }
    let out = check_safe_path(output_path)?;

    let temp = TempFolder(std::env::temp_dir().join(format!(
        "ocrcraft_redact_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    )));
    let page_pngs = rasterize_pdf_pages(path_str, 150.0, &temp.0)?;
    let page_count = page_pngs.len();

    for box_item in redactions {
        if box_item.page_index >= page_count {
            return Err(CoreError::InvalidParameter(format!(
                "redaction page_index {} out of range (document has {} pages)",
                box_item.page_index, page_count
            )));
        }
        let [x0, y0, x1, y1] = box_item.rect;
        if !(0.0..=1.0).contains(&x0)
            || !(0.0..=1.0).contains(&y0)
            || !(0.0..=1.0).contains(&x1)
            || !(0.0..=1.0).contains(&y1)
            || x1 <= x0
            || y1 <= y0
        {
            return Err(CoreError::InvalidParameter(
                "redaction rect must be normalized [x0, y0, x1, y1] with 0.0 <= x0 < x1 <= 1.0 and 0.0 <= y0 < y1 <= 1.0".to_string(),
            ));
        }
    }

    let mut applied = 0usize;
    for (p_idx, png_path) in page_pngs.iter().enumerate() {
        let page_boxes: Vec<&PdfRedactionBox> = redactions
            .iter()
            .filter(|r| r.page_index == p_idx)
            .collect();
        if page_boxes.is_empty() {
            continue;
        }
        let mut rgb = image::open(png_path)
            .map_err(|e| CoreError::Processing(format!("failed opening rasterized page: {e}")))?
            .to_rgb8();
        let (w, h) = rgb.dimensions();
        for r in page_boxes {
            let px0 = ((r.rect[0] * w as f32).floor() as u32).min(w);
            let py0 = ((r.rect[1] * h as f32).floor() as u32).min(h);
            let px1 = ((r.rect[2] * w as f32).ceil() as u32).min(w);
            let py1 = ((r.rect[3] * h as f32).ceil() as u32).min(h);
            for y in py0..py1 {
                for x in px0..px1 {
                    rgb.put_pixel(x, y, image::Rgb([0, 0, 0]));
                }
            }
            applied += 1;
        }
        save_png_preserving_dpi(
            &image::DynamicImage::ImageRgb8(rgb),
            png_path,
            Some((150.0, 150.0)),
        )?;
    }

    let page_inputs: Vec<SearchablePageInput> = page_pngs
        .iter()
        .map(|p| SearchablePageInput {
            image_path: p.clone(),
            words: Vec::new(),
            fallback_text: String::new(),
            rotation: 0,
        })
        .collect();
    let res = create_multipage_searchable_pdf(&page_inputs, &out.to_string_lossy());
    let rep = res?;

    Ok(PdfRedactReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: rep.output_path,
        page_count: rep.page_count,
        redactions_applied: applied,
        raster_dpi: 150,
        notes: "All pages rasterized to 150 DPI images and all text layers removed, including pages without redactions.".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::path::Path;

    #[test]
    fn searchable_pdf_inspect_and_transform_roundtrip() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_pdf_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("scan.png");
        let pdf_p = dir.join("searchable.pdf");
        let rot_p = dir.join("rotated.pdf");

        let img = RgbImage::from_pixel(300, 200, Rgb([255, 255, 255]));
        assert!(img.save(&img_p).is_ok());

        let words = vec![
            OcrWordBox {
                text: "Hello".to_string(),
                bbox: [20.0, 30.0, 90.0, 55.0],
            },
            OcrWordBox {
                text: "OCRCraft".to_string(),
                bbox: [100.0, 30.0, 210.0, 55.0],
            },
        ];

        let rep = create_searchable_pdf(
            &img_p.to_string_lossy(),
            &pdf_p.to_string_lossy(),
            &words,
            "Hello OCRCraft",
        )?;
        assert_eq!(rep.alignment_mode, "bbox_aligned");
        assert_eq!(rep.aligned_spans, 2);
        assert!(Path::new(&rep.output_path).exists());

        let insp = inspect_pdf(&pdf_p.to_string_lossy())?;
        assert_eq!(insp.page_count, 1);

        let tr = transform_pdf(
            &pdf_p.to_string_lossy(),
            &rot_p.to_string_lossy(),
            &[PdfPageOp {
                index: 0,
                rotation: 90,
            }],
        )?;
        assert_eq!(tr.output_pages, 1);
        let insp2 = inspect_pdf(&rot_p.to_string_lossy())?;
        assert_eq!(insp2.pages[0].rotation, 90);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn searchable_pdf_preserves_german_and_japanese_unicode_with_spaces() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_f3_unicode_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("de_ja.png");
        let pdf_p = dir.join("de_ja.pdf");
        assert!(RgbImage::from_pixel(600, 200, Rgb([255, 255, 255]))
            .save(&img_p)
            .is_ok());

        let words = vec![
            OcrWordBox {
                text: "Gr\u{00FC}\u{00DF}e".to_string(),
                bbox: [20.0, 40.0, 100.0, 70.0],
            },
            OcrWordBox {
                text: "aus".to_string(),
                bbox: [110.0, 40.0, 150.0, 70.0],
            },
            OcrWordBox {
                text: "K\u{00F6}ln,".to_string(),
                bbox: [160.0, 40.0, 220.0, 70.0],
            },
            OcrWordBox {
                text: "\u{00C4}rztekammer".to_string(),
                bbox: [230.0, 40.0, 380.0, 70.0],
            },
            OcrWordBox {
                text: "f\u{00FC}r".to_string(),
                bbox: [390.0, 40.0, 430.0, 70.0],
            },
            OcrWordBox {
                text: "Wien".to_string(),
                bbox: [440.0, 40.0, 500.0, 70.0],
            },
            OcrWordBox {
                text: "\u{6771}\u{4EAC}".to_string(),
                bbox: [20.0, 100.0, 100.0, 130.0],
            },
        ];

        create_searchable_pdf(
            &img_p.to_string_lossy(),
            &pdf_p.to_string_lossy(),
            &words,
            "",
        )?;

        let doc = Document::load(&pdf_p)
            .map_err(|e| CoreError::Processing(format!("load pdf failed: {e}")))?;
        let extracted = doc
            .extract_text(&[1])
            .map_err(|e| CoreError::Processing(format!("extract_text failed: {e}")))?;

        assert!(
            extracted.contains("Gr\u{00FC}\u{00DF}e"),
            "got: {extracted:?}"
        );
        assert!(extracted.contains("K\u{00F6}ln,"), "got: {extracted:?}");
        assert!(
            extracted.contains("\u{00C4}rztekammer"),
            "got: {extracted:?}"
        );
        assert!(extracted.contains("f\u{00FC}r"), "got: {extracted:?}");
        assert!(extracted.contains("\u{6771}\u{4EAC}"), "got: {extracted:?}");
        assert!(
            extracted.contains("Gr\u{00FC}\u{00DF}e aus K\u{00F6}ln,"),
            "spaces lost: {extracted:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn searchable_pdf_respects_png_300_dpi_for_mediabox() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_f4_dpi_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("a4_300dpi.png");
        let pdf_p = dir.join("a4_300dpi.pdf");

        // Build a 300x300 px PNG and inject a valid 300 DPI pHYs chunk (11811 px/m)
        let raw_p = dir.join("raw.png");
        assert!(RgbImage::from_pixel(300, 300, Rgb([255, 255, 255]))
            .save(&raw_p)
            .is_ok());
        let raw_bytes = std::fs::read(&raw_p).unwrap_or_default();
        // Insert pHYs right after PNG signature (8) + IHDR chunk (25) = offset 33
        let mut phys_data = Vec::new();
        phys_data.extend_from_slice(&11811u32.to_be_bytes());
        phys_data.extend_from_slice(&11811u32.to_be_bytes());
        phys_data.push(1u8); // meters
        let mut phys_chunk = Vec::new();
        phys_chunk.extend_from_slice(&(phys_data.len() as u32).to_be_bytes());
        phys_chunk.extend_from_slice(b"pHYs");
        phys_chunk.extend_from_slice(&phys_data);
        phys_chunk.extend_from_slice(&0u32.to_be_bytes()); // CRC ignored by header reader

        let mut with_phys = Vec::new();
        with_phys.extend_from_slice(&raw_bytes[..33]);
        with_phys.extend_from_slice(&phys_chunk);
        with_phys.extend_from_slice(&raw_bytes[33..]);
        let _ = std::fs::write(&img_p, with_phys);

        let rep = create_searchable_pdf(
            &img_p.to_string_lossy(),
            &pdf_p.to_string_lossy(),
            &[],
            "DPI test",
        )?;
        // 300 px at 300 DPI = 72.0 pt (not 300.0 pt!)
        assert!(
            (rep.width_pt - 72.0).abs() < 1.0 && (rep.height_pt - 72.0).abs() < 1.0,
            "expected ~72x72 pt, got {}x{} pt",
            rep.width_pt,
            rep.height_pt
        );

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn redact_pdf_burns_black_pixels_and_strips_hidden_text() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_redact_t_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("white.png");
        let src_pdf = dir.join("secret.pdf");
        let out_pdf = dir.join("redacted.pdf");

        assert!(RgbImage::from_pixel(200, 200, Rgb([255, 255, 255]))
            .save(&img_p)
            .is_ok());
        create_searchable_pdf(
            &img_p.to_string_lossy(),
            &src_pdf.to_string_lossy(),
            &[],
            "TOP SECRET IBAN AT611904300234573201",
        )?;

        let rep = redact_pdf(
            &src_pdf.to_string_lossy(),
            &out_pdf.to_string_lossy(),
            &[PdfRedactionBox {
                page_index: 0,
                rect: [0.25, 0.25, 0.75, 0.75],
            }],
        )?;
        assert_eq!(rep.page_count, 1);
        assert_eq!(rep.redactions_applied, 1);

        // Hidden text MUST be completely gone from the redacted PDF
        let insp = inspect_pdf(&out_pdf.to_string_lossy())?;
        assert!(!insp.pages[0].text_preview.contains("SECRET"));
        assert_eq!(insp.pages[0].char_count, 0);

        // Rasterized center pixel MUST be solid black (0, 0, 0) while corner stays white
        let check_dir = dir.join("check");
        let rendered = rasterize_pdf_pages(&out_pdf.to_string_lossy(), 150.0, &check_dir)?;
        let img = image::open(&rendered[0])
            .map_err(|e| CoreError::Processing(e.to_string()))?
            .to_rgb8();
        let (w, h) = img.dimensions();
        let center = img.get_pixel(w / 2, h / 2);
        let corner = img.get_pixel(4, 4);
        assert!(center[0] < 10 && center[1] < 10 && center[2] < 10);
        assert!(corner[0] > 240 && corner[1] > 240 && corner[2] > 240);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
