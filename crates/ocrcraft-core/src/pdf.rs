use std::io::Cursor;
use std::path::PathBuf;

use image::GenericImageView;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use serde::{Deserialize, Serialize};

use crate::ocr_winrt::OcrWordBox;
use crate::CoreError;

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
pub struct SearchablePdfReport {
    pub source_path: String,
    pub output_path: String,
    pub aligned_spans: usize,
    pub alignment_mode: String,
    pub width_pt: f32,
    pub height_pt: f32,
}

fn check_safe_path(raw: &str) -> Result<PathBuf, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(CoreError::InvalidParameter(
            "path must be non-empty and must not contain '..'".to_string(),
        ));
    }
    Ok(PathBuf::from(trimmed))
}

fn pdf_escape_ascii(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() {
                c as u8
            } else {
                b' '
            }
        })
        .collect()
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
    let out = check_safe_path(output_path)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::Processing(format!("failed creating output dir: {e}")))?;
        }
    }

    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let (w, h) = img.dimensions();
    let rgb = img.to_rgb8();

    let mut jpeg_buf = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_buf, 85);
    encoder
        .encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| CoreError::Processing(format!("jpeg encode failed: {e}")))?;

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();

    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });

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

    let w_f = w as f32;
    let h_f = h as f32;
    let mut ops = vec![
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                w_f.into(),
                0.into(),
                0.into(),
                h_f.into(),
                0.into(),
                0.into(),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
        Operation::new("Q", vec![]),
    ];

    let (alignment_mode, aligned_spans) = if !words.is_empty() {
        ops.push(Operation::new("BT", vec![]));
        // 3 Tr = invisible selectable text layer
        ops.push(Operation::new("Tr", vec![3.into()]));
        for word in words {
            let [x0, y0, _x1, y1] = word.bbox;
            let box_h = (y1 - y0).clamp(6.0, 48.0);
            let pdf_y = (h_f - y1).clamp(2.0, h_f);
            ops.push(Operation::new(
                "Tf",
                vec![Object::Name(b"F1".to_vec()), (box_h * 0.85).into()],
            ));
            ops.push(Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    x0.clamp(0.0, w_f).into(),
                    pdf_y.into(),
                ],
            ));
            ops.push(Operation::new(
                "Tj",
                vec![Object::string_literal(pdf_escape_ascii(&word.text))],
            ));
        }
        ops.push(Operation::new("ET", vec![]));
        ("bbox_aligned".to_string(), words.len())
    } else if !fallback_text.trim().is_empty() {
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new("Tr", vec![3.into()]));
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), 10.into()],
        ));
        ops.push(Operation::new(
            "Td",
            vec![12.into(), (h_f - 20.0).max(10.0).into()],
        ));
        ops.push(Operation::new(
            "Tj",
            vec![Object::string_literal(pdf_escape_ascii(
                fallback_text.trim(),
            ))],
        ));
        ops.push(Operation::new("ET", vec![]));
        ("page_fallback".to_string(), 1)
    } else {
        ("empty".to_string(), 0)
    };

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
        "MediaBox" => vec![0.into(), 0.into(), w_f.into(), h_f.into()],
    });

    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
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

    Ok(SearchablePdfReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: out.to_string_lossy().into_owned(),
        aligned_spans,
        alignment_mode,
        width_pt: w_f,
        height_pt: h_f,
    })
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

    let mut new_kids = Vec::new();
    for op in plan {
        if let Some(&(_page_num, page_id)) = existing_pages.get(op.index) {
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
    }

    if new_kids.is_empty() {
        return Err(CoreError::InvalidParameter(
            "no valid page indices in transform plan".to_string(),
        ));
    }

    let pages_root_id = doc
        .catalog()
        .and_then(|c| c.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|e| CoreError::Processing(format!("pdf missing Pages root: {e}")))?;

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
    doc.save(&out)
        .map_err(|e| CoreError::Processing(format!("failed saving transformed pdf: {e}")))?;

    Ok(PdfTransformReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: out.to_string_lossy().into_owned(),
        input_pages,
        output_pages,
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
}
