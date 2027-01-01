use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::PathBuf;

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};

use crate::ocr_winrt::OcrWordBox;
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

pub(crate) fn check_safe_path(raw: &str) -> Result<PathBuf, CoreError> {
    Ok(PathBuf::from(crate::paths::plain_path(raw, "path")?))
}

pub(crate) use crate::pdf_dpi::{read_file_dpi, read_image_dpi, save_png_preserving_dpi};

pub(crate) use crate::pdf_searchable::turn_image;
pub use crate::pdf_searchable::{create_multipage_searchable_pdf, create_searchable_pdf};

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
    let settings = hayro::RenderSettings::default();
    let size = hayro::PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };

    for (idx, page) in pages.iter().enumerate() {
        if only.is_some_and(|index| index != idx) {
            continue;
        }
        let pixmap = hayro::render(page, &cache, &interp, &settings, &size);
        let w = u32::from(pixmap.width());
        let h = u32::from(pixmap.height());
        // On a white background nothing is transparent.
        let img = image::RgbaImage::from_raw(w, h, pixmap.data_as_u8_slice().to_vec())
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

/// Irreversibly redact regions of a PDF at the default 150 DPI, keeping unredacted pages searchable.
pub fn redact_pdf(
    path_str: &str,
    output_path: &str,
    redactions: &[PdfRedactionBox],
) -> Result<PdfRedactReport, CoreError> {
    redact_pdf_with_options(path_str, output_path, redactions, 150, true)
}

/// Irreversibly redact regions of a PDF at `dpi` (72..=600, e.g. 150 or 300).
/// Redacted pages are rasterized via `hayro`, burned with solid black pixels, and stripped of all
/// text and annotation layers. When `keep_unredacted_searchable` is true, pages without redaction
/// boxes keep their original vector/text layers untouched.
pub fn redact_pdf_with_options(
    path_str: &str,
    output_path: &str,
    redactions: &[PdfRedactionBox],
    dpi: u32,
    keep_unredacted_searchable: bool,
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
    if !(72..=600).contains(&dpi) {
        return Err(CoreError::InvalidParameter(format!(
            "dpi must be between 72 and 600 (got {dpi})"
        )));
    }
    let out = check_safe_path(output_path)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::Processing(format!("failed creating pdf dir: {e}")))?;
        }
    }

    let dpi_f = dpi as f32;
    let temp = TempFolder(std::env::temp_dir().join(format!(
        "ocrcraft_redact_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    )));
    let page_pngs = rasterize_pdf_pages(path_str, dpi_f, &temp.0)?;
    let page_count = page_pngs.len();

    let mut redacted_pages = BTreeSet::new();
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
        redacted_pages.insert(box_item.page_index);
    }

    let mut applied = 0usize;
    let mut burned_images: Vec<Option<image::RgbImage>> = vec![None; page_count];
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
            &image::DynamicImage::ImageRgb8(rgb.clone()),
            png_path,
            Some((dpi_f, dpi_f)),
        )?;
        burned_images[p_idx] = Some(rgb);
    }

    if keep_unredacted_searchable {
        let mut doc = Document::load(&src)
            .map_err(|e| CoreError::Processing(format!("failed to load pdf for redaction: {e}")))?;
        let mut page_ids: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
        page_ids.sort_by_key(|(num, _)| *num);
        if page_ids.len() == page_count {
            for &p_idx in &redacted_pages {
                let Some(rgb) = burned_images[p_idx].as_ref() else {
                    continue;
                };
                let (w, h) = rgb.dimensions();
                let mut jpeg_buf = Cursor::new(Vec::new());
                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_buf, 92);
                enc.encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
                    .map_err(|e| {
                        CoreError::Processing(format!("failed encoding redacted page jpeg: {e}"))
                    })?;
                let img_id = doc.add_object(Stream::new(
                    dictionary! {
                        "Type" => "XObject",
                        "Subtype" => "Image",
                        "Width" => i64::from(w),
                        "Height" => i64::from(h),
                        "ColorSpace" => "DeviceRGB",
                        "BitsPerComponent" => 8,
                        "Filter" => "DCTDecode",
                    },
                    jpeg_buf.into_inner(),
                ));
                let w_pt = w as f32 * 72.0 / dpi_f;
                let h_pt = h as f32 * 72.0 / dpi_f;
                let ops = format!("q {w_pt:.2} 0 0 {h_pt:.2} 0 0 cm /ImRedacted Do Q\n");
                let content_id = doc.add_object(Stream::new(dictionary! {}, ops.into_bytes()));
                let resources_id = doc.add_object(dictionary! {
                    "XObject" => dictionary! {
                        "ImRedacted" => img_id,
                    },
                });
                let page_id = page_ids[p_idx].1;
                if let Ok(page_dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                    page_dict.set("Contents", Object::Reference(content_id));
                    page_dict.set("Resources", Object::Reference(resources_id));
                    page_dict.set(
                        "MediaBox",
                        Object::Array(vec![
                            Object::Integer(0),
                            Object::Integer(0),
                            Object::Real(w_pt),
                            Object::Real(h_pt),
                        ]),
                    );
                    page_dict.remove(b"Annots");
                    page_dict.remove(b"Rotate");
                    page_dict.remove(b"CropBox");
                    page_dict.remove(b"StructParents");
                }
            }
            doc.prune_objects();
            doc.save(&out)
                .map_err(|e| CoreError::Processing(format!("failed saving redacted pdf: {e}")))?;
            return Ok(PdfRedactReport {
                source_path: src.to_string_lossy().into_owned(),
                output_path: out.to_string_lossy().into_owned(),
                page_count,
                redactions_applied: applied,
                raster_dpi: dpi,
                notes: format!(
                    "Redacted page(s) rasterized at {dpi} DPI with all text and annotations stripped; unredacted pages kept searchable."
                ),
            });
        }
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
        raster_dpi: dpi,
        notes: format!(
            "All pages rasterized to {dpi} DPI images and all text layers removed, including pages without redactions."
        ),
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
