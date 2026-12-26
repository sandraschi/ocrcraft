//! Searchable PDFs that keep checked text, and reading only one area of a scan.

use std::path::Path;

use crate::document::read_document;
use crate::ocr_winrt::{turn_box, OcrWordBox, WinReader};
use crate::page_images::page_images;
use crate::paths::plain_path;
use crate::pdf::{
    create_multipage_searchable_pdf, read_file_dpi, save_png_preserving_dpi, turn_image,
    SearchablePageInput, SearchablePdfReport, TempFolder,
};
use crate::text_check::CheckedText;
use crate::{CoreError, OcrCraftEngine};

/// White border around an area, as readers miss words that touch the edge.
const AREA_BORDER: u32 = 16;
/// Smaller areas are enlarged before reading.
const AREA_ENLARGE_BELOW: u32 = 1500;
const AREA_MIN: u32 = 8;

/// One file for a searchable PDF.
#[derive(Debug, Clone)]
pub struct SourcePage {
    pub path: String,
    /// Text that was already read or corrected. Without it the page is read now.
    pub checked: Option<PageText>,
}

#[derive(Debug, Clone, Default)]
pub struct PageText {
    pub text: String,
    /// Words with their places in image pixels. Empty if the places are not known.
    pub words: Vec<OcrWordBox>,
}

pub(crate) fn temp_folder(name: &str) -> TempFolder {
    // The clock can stand still between two calls, so the folders are counted as well.
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    TempFolder(std::env::temp_dir().join(format!(
        "ocrcraft_{name}_{}_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )))
}

/// Take apart the text of a PDF that was read page by page ("--- Page 2 ---").
fn split_pages(text: &str, count: usize) -> Option<Vec<String>> {
    if count == 1 {
        return Some(vec![text.to_string()]);
    }
    let mut pages: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim() == format!("--- Page {} ---", pages.len() + 1) {
            pages.push(String::new());
        } else if let Some(page) = pages.last_mut() {
            page.push_str(line);
            page.push('\n');
        }
    }
    (pages.len() == count).then_some(pages)
}

/// Checked text without places: look on the scan where its words stand.
fn find_places(image: &Path, text: &str, language: Option<&str>) -> Vec<OcrWordBox> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    WinReader::new(language)
        .and_then(|reader| reader.read(image, 0))
        .map(|out| CheckedText::new(text, out.words).placed_words())
        .unwrap_or_default()
}

/// Save a copy of a page that was read lying on its side, turned upright, and turn the places
/// of its words with it. The file itself is not changed.
pub fn save_upright(
    image: &Path,
    rotation: u16,
    words: &mut [OcrWordBox],
    copy: &Path,
) -> Result<(), CoreError> {
    let img = image::open(image)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let size = (img.width() as f32, img.height() as f32);
    let dpi = read_file_dpi(image).map(|(x, y)| {
        if rotation.is_multiple_of(180) {
            (x, y)
        } else {
            (y, x)
        }
    });
    if let Some(folder) = copy.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|e| CoreError::Processing(format!("failed creating page folder: {e}")))?;
    }
    save_png_preserving_dpi(&turn_image(img, rotation), copy, dpi)?;
    for word in words {
        word.bbox = turn_box(word.bbox, size, rotation);
    }
    Ok(())
}

impl OcrCraftEngine {
    /// Write a searchable PDF. Checked text goes in as it is; other pages are read with `engine`.
    pub fn searchable_pdf(
        &mut self,
        pages: &[SourcePage],
        output_path: &str,
        engine: &str,
        language: Option<&str>,
    ) -> Result<SearchablePdfReport, CoreError> {
        let temp = temp_folder("spdf");
        let mut inputs: Vec<SearchablePageInput> = Vec::new();
        // The pictures of these documents must stay until the PDF is written.
        let mut read_now = Vec::new();
        let mut warnings = Vec::new();
        for (idx, page) in pages.iter().enumerate() {
            let path = plain_path(&page.path, "path")?;
            let file = Path::new(path);
            if !file.is_file() {
                return Err(CoreError::NotFound(format!("file not found: {path}")));
            }
            if let Some(checked) = &page.checked {
                let images = page_images(file, &temp.0.join(format!("src_{idx}")))?;
                if let Some(texts) = split_pages(&checked.text, images.len()) {
                    for (image_path, text) in images.into_iter().zip(texts) {
                        // Places on a PDF page depend on the size at which it was drawn.
                        let words = if image_path != file || checked.words.is_empty() {
                            find_places(&image_path, &text, language)
                        } else {
                            checked.words.clone()
                        };
                        inputs.push(SearchablePageInput {
                            image_path,
                            words,
                            fallback_text: text,
                            rotation: 0,
                        });
                    }
                    continue;
                }
            }
            let read = read_document(file, engine, language)?;
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            warnings.extend(read.warnings.iter().map(|w| format!("{name}: {w}")));
            inputs.extend(read.pdf_pages());
            read_now.push(read);
        }
        let mut report = create_multipage_searchable_pdf(&inputs, output_path)?;
        report.warnings = warnings;
        if let Some(first) = pages.first() {
            report.source_path.clone_from(&first.path);
        }
        Ok(report)
    }

    /// Read only one area of an image. `area` is `[x0, y0, x1, y1]` with values from 0 to 1;
    /// the places of the words are given in pixels of the whole image.
    pub fn read_area(
        &mut self,
        path: &str,
        area: [f32; 4],
        engine: &str,
        language: Option<&str>,
    ) -> Result<PageText, CoreError> {
        let img = image::open(path)
            .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
        let pixel = |part: f32, size: u32| (part.clamp(0.0, 1.0) * size as f32).round() as u32;
        let (x0, x1) = (pixel(area[0], img.width()), pixel(area[2], img.width()));
        let (y0, y1) = (pixel(area[1], img.height()), pixel(area[3], img.height()));
        if x1 < x0 + AREA_MIN || y1 < y0 + AREA_MIN {
            return Err(CoreError::InvalidParameter(
                "the area is too small to read".to_string(),
            ));
        }
        let crop = img.crop_imm(x0, y0, x1 - x0, y1 - y0);
        let zoom = if crop.width().max(crop.height()) < AREA_ENLARGE_BELOW {
            2
        } else {
            1
        };
        let (w, h) = (crop.width() * zoom, crop.height() * zoom);
        let crop = crop.resize_exact(w, h, image::imageops::FilterType::CatmullRom);
        let white = image::Rgb([255; 3]);
        let mut sheet =
            image::RgbImage::from_pixel(w + 2 * AREA_BORDER, h + 2 * AREA_BORDER, white);
        let border = i64::from(AREA_BORDER);
        image::imageops::overlay(&mut sheet, &crop.to_rgb8(), border, border);

        let temp = temp_folder("area");
        let file = temp.0.join("area.png");
        std::fs::create_dir_all(&temp.0)
            .map_err(|e| CoreError::Processing(format!("failed creating temp folder: {e}")))?;
        sheet
            .save(&file)
            .map_err(|e| CoreError::Processing(format!("failed saving area: {e}")))?;
        let read = read_document(&file, engine, language)?;
        let text = read.text();
        let mut words: Vec<OcrWordBox> = read.pages.into_iter().flat_map(|p| p.words).collect();
        let back = |v: f32, start: u32| (v - AREA_BORDER as f32) / zoom as f32 + start as f32;
        for word in &mut words {
            let [a, b, c, d] = word.bbox;
            word.bbox = [back(a, x0), back(b, y0), back(c, x0), back(d, y0)];
        }
        Ok(PageText { text, words })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::inspect_pdf;

    fn folder(name: &str) -> TempFolder {
        let dir = temp_folder(name);
        assert!(std::fs::create_dir_all(&dir.0).is_ok());
        dir
    }

    fn blank_page(dir: &TempFolder, name: &str) -> String {
        let file = dir.0.join(name);
        let img = image::RgbImage::from_pixel(400, 300, image::Rgb([255; 3]));
        assert!(img.save(&file).is_ok());
        file.to_string_lossy().into_owned()
    }

    fn word(text: &str, x: f32) -> OcrWordBox {
        OcrWordBox {
            text: text.to_string(),
            bbox: [x, 20.0, x + 50.0, 40.0],
        }
    }

    #[test]
    fn corrected_text_goes_into_the_pdf_and_other_pages_are_read() -> Result<(), CoreError> {
        let dir = folder("t_checked");
        let out = dir.0.join("out.pdf").to_string_lossy().into_owned();
        let words = vec![word("Smith", 20.0), word("Vienna", 100.0)];
        let pages = [
            SourcePage {
                path: blank_page(&dir, "a.png"),
                checked: Some(PageText {
                    text: "Smith Vienna".to_string(),
                    words,
                }),
            },
            SourcePage {
                path: blank_page(&dir, "b.png"),
                checked: None,
            },
            // Everything was deleted on purpose, so nothing may be read again.
            SourcePage {
                path: blank_page(&dir, "c.png"),
                checked: Some(PageText::default()),
            },
        ];
        let rep = OcrCraftEngine::new()?.searchable_pdf(&pages, &out, "demo", None)?;
        assert_eq!(rep.page_count, 3);
        assert_eq!(rep.alignment_mode, "bbox_aligned");
        let pages = inspect_pdf(&out)?.pages;
        assert!(pages[0].text_preview.contains("Smith Vienna"));
        assert!(pages[1].text_preview.contains("demo OCR output for b.png"));
        assert_eq!(pages[2].char_count, 0);
        Ok(())
    }

    #[test]
    fn text_of_a_pdf_is_split_only_if_the_pages_match() {
        let text = "--- Page 1 ---\nfirst\n\n--- Page 2 ---\nsecond";
        let pages = split_pages(text, 2).unwrap_or_default();
        assert_eq!(pages, ["first\n\n", "second\n"]);
        assert!(split_pages(text, 3).is_none());
        assert_eq!(split_pages("any", 1), Some(vec!["any".to_string()]));
    }

    #[test]
    fn a_tiny_area_is_refused() -> Result<(), CoreError> {
        let dir = folder("t_area");
        let page = blank_page(&dir, "a.png");
        let mut engine = OcrCraftEngine::new()?;
        assert!(engine
            .read_area(&page, [0.5, 0.5, 0.505, 0.9], "demo", None)
            .is_err());
        let read = engine.read_area(&page, [0.5, 0.5, 0.9, 0.9], "demo", None)?;
        assert!(read.text.contains("area.png"));
        Ok(())
    }
}
