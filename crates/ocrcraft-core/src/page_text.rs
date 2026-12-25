//! Searchable PDFs that keep checked text, and reading only one area of a scan.

use std::path::{Path, PathBuf};

use crate::ocr_winrt::{is_winrt_ocr_available, run_winrt_ocr, OcrWordBox};
use crate::pdf::{
    create_multipage_searchable_pdf, rasterize_pdf_pages, SearchablePageInput, SearchablePdfReport,
    TempFolder,
};
use crate::text_check::CheckedText;
use crate::{Command, CommandResult, CoreError, OcrCraftEngine};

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

fn temp_folder(name: &str) -> TempFolder {
    TempFolder(std::env::temp_dir().join(format!(
        "ocrcraft_{name}_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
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
fn find_places(image: &Path, text: &str) -> Vec<OcrWordBox> {
    if text.trim().is_empty() || !is_winrt_ocr_available() {
        return Vec::new();
    }
    run_winrt_ocr(&image.to_string_lossy())
        .map(|out| CheckedText::new(text, out.words).placed_words())
        .unwrap_or_default()
}

impl OcrCraftEngine {
    /// Write a searchable PDF. Checked text goes in as it is; other pages are read with `engine`.
    pub fn searchable_pdf(
        &mut self,
        pages: &[SourcePage],
        output_path: &str,
        engine: &str,
    ) -> Result<SearchablePdfReport, CoreError> {
        let temp = temp_folder("spdf");
        let mut inputs: Vec<SearchablePageInput> = Vec::new();
        for (idx, page) in pages.iter().enumerate() {
            let path = page.path.trim();
            if path.is_empty() || path.contains("..") {
                return Err(CoreError::InvalidParameter(
                    "path must be non-empty and must not contain '..'".to_string(),
                ));
            }
            let file = Path::new(path);
            if !file.is_file() {
                return Err(CoreError::NotFound(format!("file not found: {path}")));
            }
            let is_pdf = file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            let images: Vec<PathBuf> = if is_pdf {
                rasterize_pdf_pages(path, 150.0, &temp.0.join(format!("src_{idx}")))?
            } else {
                vec![file.to_path_buf()]
            };
            let checked = page
                .checked
                .as_ref()
                .and_then(|c| Some((split_pages(&c.text, images.len())?, &c.words)));
            if let Some((texts, words)) = checked {
                for (image_path, text) in images.into_iter().zip(texts) {
                    let words = if is_pdf || words.is_empty() {
                        find_places(&image_path, &text)
                    } else {
                        words.clone()
                    };
                    inputs.push(SearchablePageInput {
                        image_path,
                        words,
                        fallback_text: text,
                    });
                }
                continue;
            }
            for image_path in images {
                let read = self.dispatch(Command::OcrProcess {
                    path: image_path.to_string_lossy().into_owned(),
                    engine: engine.to_string(),
                })?;
                if let CommandResult::Ocr { words, text, .. } = read {
                    inputs.push(SearchablePageInput {
                        image_path,
                        words,
                        fallback_text: text,
                    });
                }
            }
        }
        create_multipage_searchable_pdf(&inputs, output_path)
    }

    /// Read only one area of an image. `area` is `[x0, y0, x1, y1]` with values from 0 to 1;
    /// the places of the words are given in pixels of the whole image.
    pub fn read_area(
        &mut self,
        path: &str,
        area: [f32; 4],
        engine: &str,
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
        let read = self.dispatch(Command::OcrProcess {
            path: file.to_string_lossy().into_owned(),
            engine: engine.to_string(),
        })?;
        let CommandResult::Ocr {
            text, mut words, ..
        } = read
        else {
            return Err(CoreError::Processing("unexpected ocr result".to_string()));
        };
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
        let rep = OcrCraftEngine::new()?.searchable_pdf(&pages, &out, "demo")?;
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
            .read_area(&page, [0.5, 0.5, 0.505, 0.9], "demo")
            .is_err());
        let read = engine.read_area(&page, [0.5, 0.5, 0.9, 0.9], "demo")?;
        assert!(read.text.contains("area.png"));
        Ok(())
    }
}
