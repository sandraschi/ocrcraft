#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

pub mod batch;
pub mod corpus;
pub mod deskew;
pub mod diff;
pub mod document;
pub mod escl;
pub mod export;
pub mod film;
pub mod folder_watch;
pub mod imaging;
mod legibility;
pub mod ocr_http;
pub mod ocr_winrt;
pub mod organizer;
pub mod page_images;
pub mod page_text;
mod paths;
pub mod pdf;
mod pdf_dpi;
pub mod pdf_edit;
mod pdf_searchable;
pub mod photo;
mod photo_handoff;
mod photo_restore;
#[cfg(target_os = "windows")]
mod printing;
pub mod roots;
pub mod scanner;
pub mod shoebox;
pub mod table_order;
pub mod text_check;
pub mod wikicraft_bridge;

use std::path::Path;

use thiserror::Error;

use crate::batch::process_hot_folder;
use crate::corpus::CorpusStore;
use crate::deskew::deskew_image;
use crate::diff::compare_texts;
use crate::escl::{capture_escl_scan, fetch_escl_capabilities};
use crate::export::{export_docx, export_epub, export_rtf, export_xlsx};
use crate::film::list_film_scanners;
use crate::imaging::{is_blank_page, remove_gutter_shadow, rotate_image, split_facing_pages};
use crate::ocr_http::{has_deepseek_key, has_mistral_key};
use crate::ocr_winrt::{is_winrt_ocr_available, ocr_languages, WinReader};
use crate::organizer::{classify_document, organize_and_file};
use crate::paths::plain_path;
use crate::pdf::{inspect_pdf, redact_pdf_with_options, transform_pdf};
use crate::photo::{
    despeckle_photo, invert_negative, ir_clean_photo, reduce_grain_photo, restore_fading_photo,
    send_to_lightcraft, send_to_photocraft, split_bed_photos,
};
use crate::roots::Roots;
use crate::scanner::{capture_scan, interleave_duplex_pages, list_scanners, photocopy_scan};
use crate::shoebox::process_shoebox;
use crate::wikicraft_bridge::{publish_to_wikicraft, search_wikicraft};

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("not_implemented: {0}")]
    NotImplemented(String),
    #[error("invalid_parameter: {0}")]
    InvalidParameter(String),
    #[error("not_found: {0}")]
    NotFound(String),
    #[error("processing_failed: {0}")]
    Processing(String),
    #[error("storage_error: {0}")]
    Storage(String),
}

pub mod commands;
pub use crate::commands::{command_catalog, Command, CommandResult, CommandSpec, EngineInfo};

#[derive(Debug)]
pub struct OcrCraftEngine {
    corpus: CorpusStore,
    /// Set for agents: the only folders their commands may use.
    roots: Option<Roots>,
}

/// 'auto' never picks a cloud service: pages leave the PC only if someone names the service.
pub(crate) fn resolve_auto_engine(
    winrt_available: bool,
    _has_mistral: bool,
    _has_deepseek: bool,
) -> Result<&'static str, CoreError> {
    if winrt_available {
        Ok("winrt")
    } else {
        Err(CoreError::NotImplemented(
            "no local offline OCR engine is available for 'auto'; enable Windows WinRT OCR or explicitly select 'ollama-vlm', 'mistral-ocr' or 'deepseek-api'".to_string(),
        ))
    }
}

fn is_ollama_reachable() -> bool {
    let host =
        std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
    let addr = host
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("127.0.0.1:11434");
    let Ok(mut addrs) = std::net::ToSocketAddrs::to_socket_addrs(addr) else {
        return false;
    };
    let Some(sock) = addrs.next() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&sock, std::time::Duration::from_millis(120)).is_ok()
}

pub(crate) fn is_same_file_target(a: &str, b: &str) -> bool {
    let pa = Path::new(a.trim());
    let pb = Path::new(b.trim());
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(pa), std::fs::canonicalize(pb)) {
        return ca == cb;
    }
    #[cfg(target_os = "windows")]
    {
        a.trim()
            .replace('/', "\\")
            .eq_ignore_ascii_case(&b.trim().replace('/', "\\"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        pa == pb
    }
}

fn ensure_output_target_safe(
    output_path: &str,
    overwrite: bool,
    forbid_same_as: Option<&str>,
) -> Result<(), CoreError> {
    let trimmed = plain_path(output_path, "output_path")?;
    if let Some(src) = forbid_same_as {
        if is_same_file_target(src, trimmed) {
            return Err(CoreError::InvalidParameter(
                "output_path must not overwrite its own source file".to_string(),
            ));
        }
    }
    if !overwrite && Path::new(trimmed).exists() {
        return Err(CoreError::InvalidParameter(format!(
            "output file already exists (pass overwrite=true to replace): {trimmed}"
        )));
    }
    Ok(())
}

impl OcrCraftEngine {
    pub fn new() -> Result<Self, CoreError> {
        Ok(Self {
            corpus: CorpusStore::open_in_memory()?,
            roots: None,
        })
    }

    pub fn open_persistent(corpus_db_path: &Path) -> Result<Self, CoreError> {
        Ok(Self {
            corpus: CorpusStore::open(corpus_db_path)?,
            roots: None,
        })
    }

    /// Open an agent-scoped engine whose Corpus Depot lives inside its write root.
    pub fn open_for_roots(roots: Roots) -> Result<Self, CoreError> {
        let db_path = roots.corpus_db_path()?;
        Ok(Self {
            corpus: CorpusStore::open(&db_path)?,
            roots: Some(roots),
        })
    }

    pub fn delete_corpus_doc(&self, id: &str) -> Result<bool, CoreError> {
        self.corpus.delete_by_id(id)
    }

    /// From now on commands may only use files in these folders.
    pub fn limit_to(&mut self, roots: Roots) {
        self.roots = Some(roots);
    }

    pub(crate) fn roots(&self) -> Option<&Roots> {
        self.roots.as_ref()
    }

    /// For an agent, a folder of its own instead of the one that a person's results go to.
    fn own_folder(&self, name: &str) -> Result<Option<String>, CoreError> {
        self.roots.as_ref().map(|r| r.own_folder(name)).transpose()
    }

    pub fn corpus(&self) -> &CorpusStore {
        &self.corpus
    }

    pub fn engines(&self) -> Vec<EngineInfo> {
        let winrt_ready = is_winrt_ocr_available();
        vec![
            EngineInfo {
                id: "winrt".to_string(),
                label: "Windows WinRT OCR".to_string(),
                available: winrt_ready,
                tier: "T1".to_string(),
                notes: "Built-in offline Windows 10/11 OCR with word bounding boxes".to_string(),
            },
            EngineInfo {
                id: "ollama-vlm".to_string(),
                label: "Ollama Vision HTTP".to_string(),
                available: is_ollama_reachable(),
                tier: "T2".to_string(),
                notes: "Local Ollama vision model via OLLAMA_HOST / OCRCRAFT_OLLAMA_MODEL"
                    .to_string(),
            },
            EngineInfo {
                id: "mistral-ocr".to_string(),
                label: "Mistral OCR Cloud".to_string(),
                available: has_mistral_key(),
                tier: "T2".to_string(),
                notes: "BYOK cloud OCR via MISTRAL_API_KEY".to_string(),
            },
            EngineInfo {
                id: "deepseek-api".to_string(),
                label: "DeepSeek Vision API".to_string(),
                available: has_deepseek_key(),
                tier: "T2".to_string(),
                notes: "BYOK cloud OCR via DEEPSEEK_API_KEY".to_string(),
            },
        ]
    }

    pub fn dispatch(&mut self, cmd: Command) -> Result<CommandResult, CoreError> {
        let cmd = match &self.roots {
            Some(roots) => roots.guard(cmd)?,
            None => cmd,
        };
        match cmd {
            Command::SystemStatus => {
                let engines = self.engines();
                let available = engines.iter().filter(|e| e.available).count();
                Ok(CommandResult::Status {
                    app: "ocrcraft".to_string(),
                    version: env!("CARGO_PKG_VERSION").to_string(),
                    available_engines: available,
                    total_engines: engines.len(),
                    corpus_count: self.corpus.len(),
                })
            }
            Command::EngineList => Ok(CommandResult::Engines {
                engines: self.engines(),
            }),
            Command::OcrProcess {
                path,
                engine,
                language,
            } => {
                let path = plain_path(&path, "path")?;
                if !Path::new(path).is_file() {
                    return Err(CoreError::NotFound(format!("file not found: {path}")));
                }
                let mut read =
                    document::read_document(Path::new(path), &engine, language.as_deref())?;
                let text = read.text();
                let readable = read.is_readable();
                let page_count = read.pages.len();
                let (words, rotation) = match read.pages.as_mut_slice() {
                    [page] => (std::mem::take(&mut page.words), page.rotation),
                    _ => (Vec::new(), 0),
                };
                Ok(CommandResult::Ocr {
                    deterministic_demo: read.engine == "demo",
                    engine: read.engine,
                    source_path: path.to_string(),
                    text,
                    words,
                    language: read.language,
                    confidence: None,
                    page_count,
                    rotation,
                    readable,
                    warnings: read.warnings,
                })
            }
            Command::OcrLanguages => Ok(CommandResult::OcrLanguages {
                languages: ocr_languages(),
                default_language: WinReader::new(None).ok().map(|r| r.language().to_string()),
            }),
            Command::DiffCompare {
                left_text,
                right_text,
                left_label,
                right_label,
            } => Ok(CommandResult::Diff(compare_texts(
                &left_text,
                &right_text,
                &left_label,
                &right_label,
            ))),
            Command::CorpusRegister {
                title,
                source_path,
                ocr_text,
                engine,
                tags,
            } => {
                if title.trim().is_empty() {
                    return Err(CoreError::InvalidParameter(
                        "title must not be empty".to_string(),
                    ));
                }
                let doc = self
                    .corpus
                    .register(title, source_path, ocr_text, engine, tags)?;
                Ok(CommandResult::CorpusItem(doc))
            }
            Command::CorpusSearch { query } => Ok(CommandResult::CorpusItems {
                documents: self.corpus.search(&query)?,
            }),
            Command::CorpusList => Ok(CommandResult::CorpusItems {
                documents: self.corpus.list()?,
            }),
            Command::ScanList => Ok(CommandResult::Scanners(list_scanners()?)),
            Command::ScanCapture {
                device_id,
                source,
                output_dir,
                mode,
                dpi,
                duplex,
            } => Ok(CommandResult::ScanCapture(capture_scan(
                device_id.as_deref(),
                &source,
                output_dir.as_deref(),
                &mode,
                dpi,
                duplex,
            )?)),
            Command::ScanEsclCapabilities { base_url } => Ok(CommandResult::EsclCapabilities(
                fetch_escl_capabilities(&base_url)?,
            )),
            Command::ScanEsclCapture {
                base_url,
                source,
                dpi,
                color_mode,
                output_dir,
                duplex,
            } => Ok(CommandResult::EsclCapture(capture_escl_scan(
                &base_url,
                &source,
                dpi,
                &color_mode,
                output_dir.as_deref(),
                duplex,
            )?)),
            Command::ScanInterleaveDuplex {
                odd_paths,
                even_paths,
                reverse_even,
            } => Ok(CommandResult::InterleavedPages {
                pages: interleave_duplex_pages(&odd_paths, &even_paths, reverse_even)?,
            }),
            Command::ImageRotate { path, degrees } => {
                Ok(CommandResult::Rotate(rotate_image(&path, degrees)?))
            }
            Command::ImageSplitSpread {
                path,
                gutter_search_ratio,
                trim_margin_px,
            } => Ok(CommandResult::SplitSpread(split_facing_pages(
                &path,
                gutter_search_ratio,
                trim_margin_px,
            )?)),
            Command::ImageCleanShadow { path, radius } => Ok(CommandResult::CleanShadow(
                remove_gutter_shadow(&path, radius)?,
            )),
            Command::ImageCheckBlank {
                path,
                ink_threshold,
            } => Ok(CommandResult::BlankPage(is_blank_page(
                &path,
                ink_threshold,
            )?)),
            Command::PdfCreateSearchable {
                image_path,
                output_path,
                engine,
                language,
                overwrite,
            } => self.dispatch(Command::PdfCreateSearchableBatch {
                image_paths: vec![image_path],
                output_path,
                engine,
                language,
                overwrite,
            }),
            Command::PdfCreateSearchableBatch {
                image_paths,
                output_path,
                engine,
                language,
                overwrite,
            } => {
                if image_paths.is_empty() {
                    return Err(CoreError::InvalidParameter(
                        "image_paths must contain at least one file".to_string(),
                    ));
                }
                ensure_output_target_safe(&output_path, overwrite, None)?;
                let pages: Vec<page_text::SourcePage> = image_paths
                    .into_iter()
                    .map(|path| page_text::SourcePage {
                        path,
                        checked: None,
                    })
                    .collect();
                Ok(CommandResult::SearchablePdf(self.searchable_pdf(
                    &pages,
                    &output_path,
                    &engine,
                    language.as_deref(),
                )?))
            }
            Command::PdfInspect { path } => Ok(CommandResult::PdfInspect(inspect_pdf(&path)?)),
            Command::PdfTransform {
                path,
                output_path,
                plan,
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, None)?;
                Ok(CommandResult::PdfTransform(transform_pdf(
                    &path,
                    &output_path,
                    &plan,
                )?))
            }
            Command::PdfRedact {
                path,
                output_path,
                redactions,
                dpi,
                keep_unredacted_searchable,
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, Some(&path))?;
                Ok(CommandResult::PdfRedact(redact_pdf_with_options(
                    &path,
                    &output_path,
                    &redactions,
                    dpi,
                    keep_unredacted_searchable,
                )?))
            }
            Command::ExportDocx {
                text,
                output_path,
                title,
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, None)?;
                Ok(CommandResult::Export(export_docx(
                    &text,
                    &output_path,
                    title.as_deref(),
                )?))
            }
            Command::ExportRtf {
                text,
                output_path,
                title,
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, None)?;
                Ok(CommandResult::Export(export_rtf(
                    &text,
                    &output_path,
                    title.as_deref(),
                )?))
            }
            Command::ExportXlsx {
                text,
                output_path,
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, None)?;
                Ok(CommandResult::Export(export_xlsx(&text, &output_path)?))
            }
            Command::ExportEpub {
                title,
                author,
                chapters,
                output_path,
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, None)?;
                Ok(CommandResult::Export(export_epub(
                    &title,
                    &author,
                    &chapters,
                    &output_path,
                )?))
            }
            Command::OrganizeClassify { title, text } => Ok(CommandResult::Classification(
                classify_document(&title, &text),
            )),
            Command::OrganizeFile {
                title,
                text,
                source_path,
                archive_root,
            } => {
                if title.trim().is_empty() {
                    return Err(CoreError::InvalidParameter(
                        "title must not be empty".to_string(),
                    ));
                }
                let rep = organize_and_file(
                    &title,
                    &text,
                    source_path.as_deref(),
                    archive_root.as_deref(),
                    self.roots(),
                )?;
                self.corpus.register(
                    title,
                    rep.markdown_path.clone(),
                    text,
                    "organizer".to_string(),
                    rep.classification.suggested_tags.clone(),
                )?;
                Ok(CommandResult::Organized(rep))
            }
            Command::WikiCraftPublish {
                title,
                ocr_text,
                slug,
                source_path,
                tags,
            } => Ok(CommandResult::WikiPublish(publish_to_wikicraft(
                &title,
                &ocr_text,
                slug.as_deref(),
                source_path.as_deref(),
                &tags,
                self.own_folder("wikicraft-export")?.as_deref(),
            )?)),
            Command::WikiCraftSearch { query } => {
                Ok(CommandResult::WikiSearch(search_wikicraft(&query)?))
            }
            Command::PhotoInvertNegative {
                path,
                color_mode,
                gamma,
            } => Ok(CommandResult::PhotoProcess(invert_negative(
                &path,
                &color_mode,
                gamma,
            )?)),
            Command::PhotoSplitBed {
                path,
                min_area_ratio,
                bg_tolerance,
            } => Ok(CommandResult::BedSplit(split_bed_photos(
                &path,
                min_area_ratio,
                bg_tolerance,
            )?)),
            Command::PhotoDespeckle { path, radius } => {
                Ok(CommandResult::PhotoProcess(despeckle_photo(&path, radius)?))
            }
            Command::PhotoCraftSend {
                path,
                label,
                dpi,
                film_mode,
            } => Ok(CommandResult::PhotoCraftHandoff(send_to_photocraft(
                &path,
                label.as_deref(),
                dpi,
                film_mode.as_deref(),
                self.own_folder("photocraft-handoff")?.as_deref(),
            )?)),
            Command::LightCraftSend {
                path,
                label,
                dpi,
                film_mode,
            } => Ok(CommandResult::PhotoCraftHandoff(send_to_lightcraft(
                &path,
                label.as_deref(),
                dpi,
                film_mode.as_deref(),
                self.own_folder("lightcraft-handoff")?.as_deref(),
            )?)),
            Command::PhotoIrClean {
                path,
                ir_path,
                strength,
                alpha_is_ir,
            } => Ok(CommandResult::PhotoProcess(ir_clean_photo(
                &path,
                ir_path.as_deref(),
                &strength,
                alpha_is_ir,
            )?)),
            Command::PhotoRestoreFading { path, strength } => Ok(CommandResult::PhotoProcess(
                restore_fading_photo(&path, strength)?,
            )),
            Command::PhotoReduceGrain { path, strength } => Ok(CommandResult::PhotoProcess(
                reduce_grain_photo(&path, &strength)?,
            )),
            Command::ScanPhotocopy {
                device_id,
                source,
                mode,
                dpi,
                duplex,
            } => Ok(CommandResult::Photocopy(photocopy_scan(
                device_id.as_deref(),
                &source,
                self.own_folder("scans")?.as_deref(),
                &mode,
                dpi,
                duplex,
            )?)),
            Command::BatchProcessFolder {
                inbox_dir,
                output_dir,
                engine,
                create_searchable_pdf,
                organize,
                move_processed,
                language,
            } => Ok(CommandResult::Batch(process_hot_folder(
                self,
                &inbox_dir,
                output_dir.as_deref(),
                &engine,
                language.as_deref(),
                create_searchable_pdf,
                organize,
                move_processed,
            )?)),
            Command::ImageDeskew {
                path,
                max_angle_deg,
            } => Ok(CommandResult::Deskew(deskew_image(&path, max_angle_deg)?)),
            Command::ShoeboxProcess {
                input_paths,
                output_dir,
                engine,
                language,
                title,
                overwrite,
            } => Ok(CommandResult::Shoebox(process_shoebox(
                &input_paths,
                &output_dir,
                &engine,
                language.as_deref(),
                title.as_deref(),
                overwrite,
                self.roots(),
            )?)),
            Command::FilmList { include_mock } => Ok(CommandResult::FilmInventory(
                list_film_scanners(include_mock),
            )),
        }
    }
}

#[cfg(test)]
mod tests_core;
