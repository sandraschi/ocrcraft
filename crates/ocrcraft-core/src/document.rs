//! Reading a whole document. Text, searchable PDFs, the hot folder and the window all use this,
//! so a page that one of them sees cannot be missing in another.

use std::path::{Path, PathBuf};

use crate::legibility::Legibility;
use crate::ocr_http::{
    has_deepseek_key, has_mistral_key, run_deepseek_api, run_mistral_ocr, run_ollama_vlm,
};
use crate::ocr_winrt::{is_winrt_ocr_available, ocr_languages, OcrWordBox, WinReader};
use crate::page_images::page_images;
use crate::page_text::temp_folder;
use crate::pdf::{SearchablePageInput, TempFolder};
use crate::{resolve_auto_engine, CoreError};

/// One page as it was read.
#[derive(Debug, Clone)]
pub struct PageRead {
    /// The picture that was read; deleted together with the document.
    pub image: PathBuf,
    pub text: String,
    /// Words with their places in pixels of the picture.
    pub words: Vec<OcrWordBox>,
    /// The picture must be turned clockwise by so many degrees to stand upright.
    pub rotation: u16,
    /// There is text, but it makes no sense.
    pub noise: bool,
}

impl PageRead {
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

#[derive(Debug)]
pub struct DocumentRead {
    pub pages: Vec<PageRead>,
    pub engine: String,
    pub language: String,
    /// What a person should know: pages without text, noise, pages that were turned.
    pub warnings: Vec<String>,
    _pictures: TempFolder,
}

impl DocumentRead {
    /// All text; several pages are marked with `--- Page 2 ---`.
    pub fn text(&self) -> String {
        if let [page] = self.pages.as_slice() {
            return page.text.clone();
        }
        let pages: Vec<String> = self
            .pages
            .iter()
            .enumerate()
            .map(|(idx, page)| format!("--- Page {} ---\n{}", idx + 1, page.text))
            .collect();
        pages.join("\n\n")
    }

    /// False if a person has to look: no text at all, or a page that was read as noise. Empty
    /// pages between others are common and only noted.
    pub fn is_readable(&self) -> bool {
        self.pages.iter().any(|p| !p.is_empty()) && !self.pages.iter().any(|p| p.noise)
    }

    pub(crate) fn pdf_pages(&self) -> Vec<SearchablePageInput> {
        self.pages
            .iter()
            .map(|page| SearchablePageInput {
                image_path: page.image.clone(),
                words: page.words.clone(),
                fallback_text: page.text.clone(),
                rotation: page.rotation,
            })
            .collect()
    }
}

/// Read with the Windows reader. A page that looks like noise is tried in the other directions.
fn read_upright(reader: &WinReader, image: &Path) -> Result<PageRead, CoreError> {
    let mut best = reader.read(image, 0)?;
    let mut rotation = 0;
    let mut quality = Legibility::of(&best.text);
    // Empty pages are tried as well: text on its side is sometimes not seen at all.
    if quality.is_doubtful() {
        for degrees in [180, 90, 270] {
            let turned = reader.read(image, degrees)?;
            let found = Legibility::of(&turned.text);
            if found.beats(&quality) {
                (best, rotation, quality) = (turned, degrees, found);
            }
        }
    }
    let noise = !best.text.trim().is_empty() && quality.is_noise();
    Ok(PageRead {
        image: image.to_path_buf(),
        text: best.text,
        words: best.words,
        rotation,
        noise,
    })
}

fn notes(pages: &[PageRead], is_windows: bool) -> Vec<String> {
    let mut notes = Vec::new();
    for (idx, page) in pages.iter().enumerate() {
        let place = if pages.len() > 1 {
            format!("page {}: ", idx + 1)
        } else {
            String::new()
        };
        if page.is_empty() {
            let mut note = format!("{place}no text was found");
            if is_windows {
                let tags: Vec<String> = ocr_languages().into_iter().map(|l| l.tag).collect();
                note.push_str(&format!(
                    "; if there is text, choose its language (Windows can read here: {})",
                    tags.join(", ")
                ));
            }
            notes.push(note);
        } else if page.noise {
            notes.push(format!(
                "{place}the result looks like noise and not like text; check the scan and its language"
            ));
        }
        if page.rotation != 0 {
            notes.push(format!(
                "{place}the page does not stand upright and was turned by {} degrees to read it",
                page.rotation
            ));
        }
    }
    notes
}

/// Read every page of a picture, TIFF or PDF. `language` is a tag such as "de" and only counts
/// for the Windows reader.
pub fn read_document(
    path: &Path,
    engine: &str,
    language: Option<&str>,
) -> Result<DocumentRead, CoreError> {
    let engine = match engine.trim() {
        "" | "auto" => resolve_auto_engine(
            is_winrt_ocr_available(),
            has_mistral_key(),
            has_deepseek_key(),
        )?,
        other => other,
    };
    let language = language.map(str::trim).filter(|l| !l.is_empty());
    let reader = match engine {
        "winrt" => Some(WinReader::new(language)?),
        "ollama-vlm" | "mistral-ocr" | "deepseek-api" | "demo" => None,
        other => {
            return Err(CoreError::NotImplemented(format!(
                "there is no reader '{other}'; use 'auto', 'winrt', 'ollama-vlm', 'mistral-ocr' or 'deepseek-api'"
            )))
        }
    };

    let folder = temp_folder("read");
    let images = page_images(path, &folder.0)?;
    let mut pages = Vec::with_capacity(images.len());
    for image in images {
        if let Some(reader) = &reader {
            pages.push(read_upright(reader, &image)?);
            continue;
        }
        let file = image.to_string_lossy();
        let text = match engine {
            "ollama-vlm" => run_ollama_vlm(&file)?,
            "mistral-ocr" => run_mistral_ocr(&file)?,
            "deepseek-api" => run_deepseek_api(&file)?,
            // For tests only: says which file it was given.
            _ => format!(
                "Deterministic demo OCR output for {}",
                image.file_name().unwrap_or_default().to_string_lossy()
            ),
        };
        pages.push(PageRead {
            image,
            text,
            words: Vec::new(),
            rotation: 0,
            noise: false,
        });
    }

    let mut warnings = notes(&pages, reader.is_some());
    if language.is_some() && reader.is_none() {
        warnings.push(format!(
            "the language is only used by the Windows reader, not by '{engine}'"
        ));
    }
    let language = match &reader {
        Some(reader) => reader.language().to_string(),
        None => "auto".to_string(),
    };
    Ok(DocumentRead {
        pages,
        engine: engine.to_string(),
        language,
        warnings,
        _pictures: folder,
    })
}
