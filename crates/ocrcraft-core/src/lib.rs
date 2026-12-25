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
pub mod diff;
pub mod escl;
pub mod export;
pub mod imaging;
pub mod ocr_http;
pub mod ocr_winrt;
pub mod organizer;
pub mod pdf;
pub mod pdf_edit;
pub mod photo;
pub mod scanner;
pub mod wikicraft_bridge;

use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::batch::{process_hot_folder, BatchReport};
use crate::corpus::{CorpusDocument, CorpusStore};
use crate::diff::{compare_texts, DiffReport};
use crate::escl::{
    capture_escl_scan, fetch_escl_capabilities, EsclCapabilities, EsclCaptureReport,
};
use crate::export::{export_docx, export_epub, export_rtf, export_xlsx, EpubChapter, ExportReport};
use crate::imaging::{
    is_blank_page, remove_gutter_shadow, rotate_image, split_facing_pages, BlankPageReport,
    CleanShadowReport, RotateReport, SplitSpreadReport,
};
use crate::ocr_http::{
    has_deepseek_key, has_mistral_key, run_deepseek_api, run_mistral_ocr, run_ollama_vlm,
};
use crate::ocr_winrt::{is_winrt_ocr_available, run_winrt_ocr, OcrWordBox};
use crate::organizer::{
    classify_document, organize_and_file, ClassificationReport, FileOrganizeReport,
};
use crate::pdf::{
    create_multipage_searchable_pdf, inspect_pdf, rasterize_pdf_pages, redact_pdf, transform_pdf,
    PdfInspectReport, PdfPageOp, PdfRedactReport, PdfRedactionBox, PdfTransformReport,
    SearchablePageInput, SearchablePdfReport,
};
use crate::photo::{
    despeckle_photo, invert_negative, ir_clean_photo, reduce_grain_photo, restore_fading_photo,
    send_to_lightcraft, send_to_photocraft, split_bed_photos, BedSplitReport,
    PhotoCraftHandoffReport, PhotoProcessReport,
};
use crate::scanner::{
    capture_scan, interleave_duplex_pages, list_scanners, photocopy_scan, PhotocopyReport,
    ScanCaptureReport, ScannerInventory,
};
use crate::wikicraft_bridge::{
    publish_to_wikicraft, search_wikicraft, WikiPublishReport, WikiSearchReport,
};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandSpec {
    pub id: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineInfo {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub tier: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", content = "params", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "system.status")]
    SystemStatus,
    #[serde(rename = "engine.list")]
    EngineList,
    #[serde(rename = "ocr.process")]
    OcrProcess {
        path: String,
        #[serde(default = "default_engine")]
        engine: String,
    },
    #[serde(rename = "diff.compare")]
    DiffCompare {
        left_text: String,
        right_text: String,
        #[serde(default = "default_left_label")]
        left_label: String,
        #[serde(default = "default_right_label")]
        right_label: String,
    },
    #[serde(rename = "corpus.register")]
    CorpusRegister {
        title: String,
        source_path: String,
        ocr_text: String,
        #[serde(default = "default_engine")]
        engine: String,
        #[serde(default)]
        tags: Vec<String>,
    },
    #[serde(rename = "corpus.search")]
    CorpusSearch { query: String },
    #[serde(rename = "corpus.list")]
    CorpusList,
    #[serde(rename = "scan.list")]
    ScanList,
    #[serde(rename = "scan.capture")]
    ScanCapture {
        #[serde(default)]
        device_id: Option<String>,
        #[serde(default = "default_scan_source")]
        source: String,
        #[serde(default)]
        output_dir: Option<String>,
        #[serde(default = "default_scan_mode")]
        mode: String,
        #[serde(default)]
        dpi: Option<u32>,
        #[serde(default)]
        duplex: bool,
    },
    #[serde(rename = "scan.escl_capabilities")]
    ScanEsclCapabilities { base_url: String },
    #[serde(rename = "scan.escl_capture")]
    ScanEsclCapture {
        base_url: String,
        #[serde(default = "default_scan_source")]
        source: String,
        #[serde(default = "default_escl_dpi")]
        dpi: u32,
        #[serde(default = "default_escl_color")]
        color_mode: String,
        #[serde(default)]
        output_dir: Option<String>,
        #[serde(default)]
        duplex: bool,
    },
    #[serde(rename = "scan.interleave_duplex")]
    ScanInterleaveDuplex {
        odd_paths: Vec<String>,
        even_paths: Vec<String>,
        #[serde(default = "default_true")]
        reverse_even: bool,
    },
    #[serde(rename = "image.rotate")]
    ImageRotate { path: String, degrees: u16 },
    #[serde(rename = "image.split_spread")]
    ImageSplitSpread {
        path: String,
        #[serde(default = "default_gutter_ratio")]
        gutter_search_ratio: f32,
        #[serde(default = "default_trim_margin")]
        trim_margin_px: u32,
    },
    #[serde(rename = "image.clean_shadow")]
    ImageCleanShadow {
        path: String,
        #[serde(default = "default_shadow_radius")]
        radius: u32,
    },
    #[serde(rename = "image.check_blank")]
    ImageCheckBlank {
        path: String,
        #[serde(default = "default_ink_threshold")]
        ink_threshold: f64,
    },
    #[serde(rename = "pdf.create_searchable")]
    PdfCreateSearchable {
        image_path: String,
        output_path: String,
        #[serde(default = "default_engine")]
        engine: String,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "pdf.create_searchable_batch")]
    PdfCreateSearchableBatch {
        image_paths: Vec<String>,
        output_path: String,
        #[serde(default = "default_engine")]
        engine: String,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "pdf.inspect")]
    PdfInspect { path: String },
    #[serde(rename = "pdf.transform")]
    PdfTransform {
        path: String,
        output_path: String,
        plan: Vec<PdfPageOp>,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "pdf.redact")]
    PdfRedact {
        path: String,
        output_path: String,
        redactions: Vec<PdfRedactionBox>,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "export.docx")]
    ExportDocx {
        text: String,
        output_path: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "export.rtf")]
    ExportRtf {
        text: String,
        output_path: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "export.xlsx")]
    ExportXlsx {
        text: String,
        output_path: String,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "export.epub")]
    ExportEpub {
        title: String,
        #[serde(default)]
        author: String,
        chapters: Vec<EpubChapter>,
        output_path: String,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "organize.classify")]
    OrganizeClassify { title: String, text: String },
    #[serde(rename = "organize.file")]
    OrganizeFile {
        title: String,
        text: String,
        #[serde(default)]
        source_path: Option<String>,
        #[serde(default)]
        archive_root: Option<String>,
    },
    #[serde(rename = "wikicraft.publish")]
    WikiCraftPublish {
        title: String,
        ocr_text: String,
        #[serde(default)]
        slug: Option<String>,
        #[serde(default)]
        source_path: Option<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
    #[serde(rename = "wikicraft.search")]
    WikiCraftSearch { query: String },
    #[serde(rename = "photo.invert_negative")]
    PhotoInvertNegative {
        path: String,
        #[serde(default = "default_negative_mode")]
        color_mode: String,
        #[serde(default = "default_gamma")]
        gamma: f32,
    },
    #[serde(rename = "photo.split_bed")]
    PhotoSplitBed {
        path: String,
        #[serde(default = "default_min_area_ratio")]
        min_area_ratio: f32,
        #[serde(default = "default_bg_tolerance")]
        bg_tolerance: u8,
    },
    #[serde(rename = "photo.despeckle")]
    PhotoDespeckle {
        path: String,
        #[serde(default = "default_despeckle_radius")]
        radius: u32,
    },
    #[serde(rename = "photocraft.send")]
    PhotoCraftSend {
        path: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        dpi: Option<u32>,
        #[serde(default)]
        film_mode: Option<String>,
    },
    #[serde(rename = "lightcraft.send")]
    LightCraftSend {
        path: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        dpi: Option<u32>,
        #[serde(default)]
        film_mode: Option<String>,
    },
    #[serde(rename = "photo.ir_clean")]
    PhotoIrClean {
        path: String,
        #[serde(default)]
        ir_path: Option<String>,
        #[serde(default = "default_strength_medium")]
        strength: String,
        #[serde(default)]
        alpha_is_ir: bool,
    },
    #[serde(rename = "photo.restore_fading")]
    PhotoRestoreFading {
        path: String,
        #[serde(default = "default_fading_strength")]
        strength: f32,
    },
    #[serde(rename = "photo.reduce_grain")]
    PhotoReduceGrain {
        path: String,
        #[serde(default = "default_strength_medium")]
        strength: String,
    },
    #[serde(rename = "scan.photocopy")]
    ScanPhotocopy {
        #[serde(default)]
        device_id: Option<String>,
        #[serde(default = "default_scan_source")]
        source: String,
        #[serde(default = "default_scan_mode")]
        mode: String,
        #[serde(default)]
        dpi: Option<u32>,
        #[serde(default)]
        duplex: bool,
    },
    #[serde(rename = "batch.process_folder")]
    BatchProcessFolder {
        inbox_dir: String,
        #[serde(default)]
        output_dir: Option<String>,
        #[serde(default = "default_engine")]
        engine: String,
        #[serde(default = "default_true")]
        create_searchable_pdf: bool,
        #[serde(default = "default_true")]
        organize: bool,
        #[serde(default = "default_true")]
        move_processed: bool,
    },
}

fn default_true() -> bool {
    true
}

fn default_escl_dpi() -> u32 {
    300
}

fn default_escl_color() -> String {
    "color".to_string()
}

fn default_scan_mode() -> String {
    "document".to_string()
}

fn default_negative_mode() -> String {
    "c41".to_string()
}

fn default_gamma() -> f32 {
    1.0
}

fn default_min_area_ratio() -> f32 {
    0.03
}

fn default_bg_tolerance() -> u8 {
    24
}

fn default_despeckle_radius() -> u32 {
    1
}

fn default_strength_medium() -> String {
    "medium".to_string()
}

fn default_fading_strength() -> f32 {
    0.8
}

fn default_scan_source() -> String {
    "default".to_string()
}

fn default_engine() -> String {
    "auto".to_string()
}

fn default_left_label() -> String {
    "Original".to_string()
}

fn default_right_label() -> String {
    "Revised".to_string()
}

fn default_gutter_ratio() -> f32 {
    0.2
}

fn default_trim_margin() -> u32 {
    4
}

fn default_shadow_radius() -> u32 {
    12
}

fn default_ink_threshold() -> f64 {
    0.005
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CommandResult {
    Status {
        app: String,
        version: String,
        available_engines: usize,
        total_engines: usize,
        corpus_count: usize,
    },
    Engines {
        engines: Vec<EngineInfo>,
    },
    Ocr {
        engine: String,
        source_path: String,
        text: String,
        words: Vec<OcrWordBox>,
        language: String,
        confidence: Option<f32>,
        deterministic_demo: bool,
    },
    Diff(DiffReport),
    CorpusItem(CorpusDocument),
    CorpusItems {
        documents: Vec<CorpusDocument>,
    },
    Scanners(ScannerInventory),
    ScanCapture(ScanCaptureReport),
    Photocopy(PhotocopyReport),
    EsclCapabilities(EsclCapabilities),
    EsclCapture(EsclCaptureReport),
    InterleavedPages {
        pages: Vec<String>,
    },
    Rotate(RotateReport),
    SplitSpread(SplitSpreadReport),
    CleanShadow(CleanShadowReport),
    BlankPage(BlankPageReport),
    SearchablePdf(SearchablePdfReport),
    PdfInspect(PdfInspectReport),
    PdfTransform(PdfTransformReport),
    PdfRedact(PdfRedactReport),
    Export(ExportReport),
    Classification(ClassificationReport),
    Organized(FileOrganizeReport),
    WikiPublish(WikiPublishReport),
    WikiSearch(WikiSearchReport),
    PhotoProcess(PhotoProcessReport),
    BedSplit(BedSplitReport),
    PhotoCraftHandoff(PhotoCraftHandoffReport),
    Batch(BatchReport),
}

pub fn command_catalog() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "system.status".to_string(),
            description: "Return app version, available OCR engines, and corpus stats".to_string(),
        },
        CommandSpec {
            id: "engine.list".to_string(),
            description: "List registered OCR engines and their availability".to_string(),
        },
        CommandSpec {
            id: "ocr.process".to_string(),
            description: "Run OCR on a document path using the selected engine".to_string(),
        },
        CommandSpec {
            id: "diff.compare".to_string(),
            description:
                "Compare two texts and return similarity, summary, hunks, and unified diff"
                    .to_string(),
        },
        CommandSpec {
            id: "corpus.register".to_string(),
            description: "Register an OCR document in the local Corpus Depot".to_string(),
        },
        CommandSpec {
            id: "corpus.search".to_string(),
            description: "Search the Corpus Depot by text query or tag".to_string(),
        },
        CommandSpec {
            id: "corpus.list".to_string(),
            description: "List registered documents in the Corpus Depot".to_string(),
        },
        CommandSpec {
            id: "scan.list".to_string(),
            description: "List connected WIA/TWAIN/eSCL scanners".to_string(),
        },
        CommandSpec {
            id: "scan.capture".to_string(),
            description: "Capture a scan from a connected flatbed or feeder scanner".to_string(),
        },
        CommandSpec {
            id: "scan.escl_capabilities".to_string(),
            description: "Query capabilities of an AirScan / eSCL network scanner over HTTP"
                .to_string(),
        },
        CommandSpec {
            id: "scan.escl_capture".to_string(),
            description: "Capture a scan over HTTP from an AirScan / eSCL network scanner"
                .to_string(),
        },
        CommandSpec {
            id: "scan.interleave_duplex".to_string(),
            description:
                "Interleave odd and even page stacks from a manual duplex scan into reading order"
                    .to_string(),
        },
        CommandSpec {
            id: "image.rotate".to_string(),
            description: "Rotate a scanned page image by 90, 180, or 270 degrees".to_string(),
        },
        CommandSpec {
            id: "image.split_spread".to_string(),
            description: "Split a two-page book spread along the center spine gutter".to_string(),
        },
        CommandSpec {
            id: "image.clean_shadow".to_string(),
            description: "Normalize uneven book-spine lighting and gutter shadows".to_string(),
        },
        CommandSpec {
            id: "image.check_blank".to_string(),
            description: "Detect whether a scanned page image is effectively blank".to_string(),
        },
        CommandSpec {
            id: "pdf.create_searchable".to_string(),
            description: "Run OCR on an image or PDF and build a word-aligned searchable PDF"
                .to_string(),
        },
        CommandSpec {
            id: "pdf.create_searchable_batch".to_string(),
            description:
                "Run OCR on multiple images or PDFs in order and combine them into one searchable PDF"
                    .to_string(),
        },
        CommandSpec {
            id: "pdf.inspect".to_string(),
            description: "Inspect a PDF and return page count, rotations, and text previews"
                .to_string(),
        },
        CommandSpec {
            id: "pdf.transform".to_string(),
            description: "Reorder, drop, and rotate pages in a PDF".to_string(),
        },
        CommandSpec {
            id: "pdf.redact".to_string(),
            description:
                "Irreversibly burn solid black redaction boxes into PDF pages (rasterizes every page to 150 DPI and removes all text layers, including unredacted pages)"
                    .to_string(),
        },
        CommandSpec {
            id: "export.docx".to_string(),
            description: "Export OCR text and Markdown tables to a Word .docx file".to_string(),
        },
        CommandSpec {
            id: "export.rtf".to_string(),
            description: "Export OCR text and Markdown tables to a Rich Text Format .rtf file"
                .to_string(),
        },
        CommandSpec {
            id: "export.xlsx".to_string(),
            description: "Export OCR tables or structured lines to an Excel .xlsx workbook"
                .to_string(),
        },
        CommandSpec {
            id: "export.epub".to_string(),
            description: "Assemble scanned book chapters into an EPUB 3 ebook".to_string(),
        },
        CommandSpec {
            id: "organize.classify".to_string(),
            description: "Classify an OCR document by category, date, amount, and suggested tags"
                .to_string(),
        },
        CommandSpec {
            id: "organize.file".to_string(),
            description:
                "File a scanned document and Markdown sidecar into a category/year archive"
                    .to_string(),
        },
        CommandSpec {
            id: "wikicraft.publish".to_string(),
            description: "Publish an OCR document with wiki-links directly into WikiCraft"
                .to_string(),
        },
        CommandSpec {
            id: "wikicraft.search".to_string(),
            description: "Search related pages in a running WikiCraft instance".to_string(),
        },
        CommandSpec {
            id: "photo.invert_negative".to_string(),
            description: "Invert a scanned C-41 color or B&W film negative into a positive image"
                .to_string(),
        },
        CommandSpec {
            id: "photo.split_bed".to_string(),
            description:
                "Auto-crop multiple photos or mounted 35mm slides from a single flatbed scan"
                    .to_string(),
        },
        CommandSpec {
            id: "photo.despeckle".to_string(),
            description: "Apply a median dust and scratch cleanup pass to a scanned photo or slide"
                .to_string(),
        },
        CommandSpec {
            id: "photocraft.send".to_string(),
            description:
                "Stage a scanned photo or slide with metadata and open it in StoryTold PhotoCraft"
                    .to_string(),
        },
        CommandSpec {
            id: "lightcraft.send".to_string(),
            description:
                "Stage a scanned photo or slide with metadata and open it in StoryTold LightCraft"
                    .to_string(),
        },
        CommandSpec {
            id: "photo.ir_clean".to_string(),
            description:
                "Remove dust and scratches using an infrared channel (RGBI 4-channel or paired IR scan) for C-41/E-6 dye films"
                    .to_string(),
        },
        CommandSpec {
            id: "photo.restore_fading".to_string(),
            description:
                "Correct archival color-fade cast on aged slides and prints via per-channel black/white point rebalancing"
                    .to_string(),
        },
        CommandSpec {
            id: "photo.reduce_grain".to_string(),
            description:
                "Apply edge-preserving film grain reduction (light, medium, heavy) to a scanned slide or negative"
                    .to_string(),
        },
        CommandSpec {
            id: "scan.photocopy".to_string(),
            description:
                "1-click photocopy: scan page(s) from the connected scanner and send directly to the default system printer"
                    .to_string(),
        },
        CommandSpec {
            id: "batch.process_folder".to_string(),
            description:
                "Run Hot Folder batch OCR, searchable PDF export, and auto-organization on an inbox folder"
                    .to_string(),
        },
    ]
}

#[derive(Debug)]
pub struct OcrCraftEngine {
    corpus: CorpusStore,
}

fn resolve_auto_engine(
    winrt_available: bool,
    _has_mistral: bool,
    _has_deepseek: bool,
) -> Result<&'static str, CoreError> {
    if winrt_available {
        Ok("winrt")
    } else {
        Err(CoreError::NotImplemented(
            "no local offline OCR engine is available for 'auto'; enable Windows WinRT OCR or explicitly select 'ollama-vlm', 'mistral-ocr', 'deepseek-api', or 'demo'".to_string(),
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
    let trimmed = output_path.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(CoreError::InvalidParameter(
            "output_path must be non-empty and must not contain '..'".to_string(),
        ));
    }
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
        })
    }

    pub fn open_persistent(corpus_db_path: &Path) -> Result<Self, CoreError> {
        Ok(Self {
            corpus: CorpusStore::open(corpus_db_path)?,
        })
    }

    pub fn delete_corpus_doc(&self, id: &str) -> Result<bool, CoreError> {
        self.corpus.delete_by_id(id)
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
                id: "demo".to_string(),
                label: "Demo Oracle".to_string(),
                available: true,
                tier: "T0".to_string(),
                notes: "Deterministic offline test oracle".to_string(),
            },
            EngineInfo {
                id: "onnx-indra".to_string(),
                label: "Indra-OCR 1M (ONNX)".to_string(),
                available: false,
                tier: "T2".to_string(),
                notes: "Planned in v0.3.0 via ort".to_string(),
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
            Command::OcrProcess { path, engine } => {
                let trimmed = path.trim();
                if trimmed.is_empty() || trimmed.contains("..") {
                    return Err(CoreError::InvalidParameter(
                        "path must be non-empty and must not contain '..'".to_string(),
                    ));
                }
                if !Path::new(trimmed).is_file() {
                    return Err(CoreError::NotFound(format!("file not found: {trimmed}")));
                }
                let is_pdf = Path::new(trimmed)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
                if is_pdf {
                    let temp_dir = std::env::temp_dir().join(format!(
                        "ocrcraft_pdf_ocr_{}_{}",
                        std::process::id(),
                        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
                    ));
                    let page_pngs = rasterize_pdf_pages(trimmed, 150.0, &temp_dir)?;
                    let mut page_texts = Vec::with_capacity(page_pngs.len());
                    let mut all_words = Vec::new();
                    let mut out_engine = engine.clone();
                    let mut out_lang = "auto".to_string();
                    let mut is_demo = false;
                    let multi = page_pngs.len() > 1;
                    for (idx, png_path) in page_pngs.iter().enumerate() {
                        let page_res = self.dispatch(Command::OcrProcess {
                            path: png_path.to_string_lossy().into_owned(),
                            engine: engine.clone(),
                        });
                        match page_res {
                            Ok(CommandResult::Ocr {
                                engine: eng_used,
                                text,
                                words,
                                language,
                                deterministic_demo,
                                ..
                            }) => {
                                out_engine = eng_used;
                                out_lang = language;
                                is_demo = deterministic_demo;
                                if multi {
                                    page_texts.push(format!("--- Page {} ---\n{text}", idx + 1));
                                } else {
                                    page_texts.push(text);
                                    all_words = words;
                                }
                            }
                            Ok(_) => {}
                            Err(err) => {
                                let _ = std::fs::remove_dir_all(&temp_dir);
                                return Err(err);
                            }
                        }
                    }
                    let _ = std::fs::remove_dir_all(&temp_dir);
                    return Ok(CommandResult::Ocr {
                        engine: out_engine,
                        source_path: trimmed.to_string(),
                        text: page_texts.join("\n\n"),
                        words: all_words,
                        language: out_lang,
                        confidence: None,
                        deterministic_demo: is_demo,
                    });
                }
                let resolved = if engine == "auto" {
                    resolve_auto_engine(
                        is_winrt_ocr_available(),
                        has_mistral_key(),
                        has_deepseek_key(),
                    )?
                } else {
                    engine.as_str()
                };

                match resolved {
                    "winrt" => {
                        let out = run_winrt_ocr(trimmed)?;
                        Ok(CommandResult::Ocr {
                            engine: "winrt".to_string(),
                            source_path: trimmed.to_string(),
                            text: out.text,
                            words: out.words,
                            language: out.language,
                            confidence: None,
                            deterministic_demo: false,
                        })
                    }
                    "ollama-vlm" => {
                        let text = run_ollama_vlm(trimmed)?;
                        Ok(CommandResult::Ocr {
                            engine: "ollama-vlm".to_string(),
                            source_path: trimmed.to_string(),
                            text,
                            words: Vec::new(),
                            language: "auto".to_string(),
                            confidence: None,
                            deterministic_demo: false,
                        })
                    }
                    "mistral-ocr" => {
                        let text = run_mistral_ocr(trimmed)?;
                        Ok(CommandResult::Ocr {
                            engine: "mistral-ocr".to_string(),
                            source_path: trimmed.to_string(),
                            text,
                            words: Vec::new(),
                            language: "auto".to_string(),
                            confidence: None,
                            deterministic_demo: false,
                        })
                    }
                    "deepseek-api" => {
                        let text = run_deepseek_api(trimmed)?;
                        Ok(CommandResult::Ocr {
                            engine: "deepseek-api".to_string(),
                            source_path: trimmed.to_string(),
                            text,
                            words: Vec::new(),
                            language: "auto".to_string(),
                            confidence: None,
                            deterministic_demo: false,
                        })
                    }
                    "demo" => {
                        let file_name = Path::new(trimmed)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("document");
                        Ok(CommandResult::Ocr {
                            engine: "demo".to_string(),
                            source_path: trimmed.to_string(),
                            text: format!("Deterministic demo OCR output for {file_name}"),
                            words: Vec::new(),
                            language: "en".to_string(),
                            confidence: None,
                            deterministic_demo: true,
                        })
                    }
                    other => Err(CoreError::NotImplemented(format!(
                        "OCR engine '{other}' is not implemented; use 'auto', 'winrt', 'ollama-vlm', 'mistral-ocr', 'deepseek-api', or 'demo'"
                    ))),
                }
            }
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
                overwrite,
            } => self.dispatch(Command::PdfCreateSearchableBatch {
                image_paths: vec![image_path],
                output_path,
                engine,
                overwrite,
            }),
            Command::PdfCreateSearchableBatch {
                image_paths,
                output_path,
                engine,
                overwrite,
            } => {
                if image_paths.is_empty() {
                    return Err(CoreError::InvalidParameter(
                        "image_paths must contain at least one file".to_string(),
                    ));
                }
                ensure_output_target_safe(&output_path, overwrite, None)?;
                let temp_dir = std::env::temp_dir().join(format!(
                    "ocrcraft_spdf_{}_{}",
                    std::process::id(),
                    chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
                ));
                let mut page_inputs: Vec<SearchablePageInput> = Vec::new();
                for (idx, raw_path) in image_paths.iter().enumerate() {
                    let trimmed = raw_path.trim();
                    if trimmed.is_empty() || trimmed.contains("..") {
                        let _ = std::fs::remove_dir_all(&temp_dir);
                        return Err(CoreError::InvalidParameter(
                            "path must be non-empty and must not contain '..'".to_string(),
                        ));
                    }
                    let p = Path::new(trimmed);
                    if !p.is_file() {
                        let _ = std::fs::remove_dir_all(&temp_dir);
                        return Err(CoreError::NotFound(format!("file not found: {trimmed}")));
                    }
                    let is_pdf = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
                    let expanded: Vec<std::path::PathBuf> = if is_pdf {
                        let sub = temp_dir.join(format!("src_{idx}"));
                        match rasterize_pdf_pages(trimmed, 150.0, &sub) {
                            Ok(list) => list,
                            Err(err) => {
                                let _ = std::fs::remove_dir_all(&temp_dir);
                                return Err(err);
                            }
                        }
                    } else {
                        vec![p.to_path_buf()]
                    };
                    for img_p in expanded {
                        let ocr_res = self.dispatch(Command::OcrProcess {
                            path: img_p.to_string_lossy().into_owned(),
                            engine: engine.clone(),
                        });
                        match ocr_res {
                            Ok(CommandResult::Ocr { words, text, .. }) => {
                                page_inputs.push(SearchablePageInput {
                                    image_path: img_p,
                                    words,
                                    fallback_text: text,
                                });
                            }
                            Ok(_) => {}
                            Err(err) => {
                                let _ = std::fs::remove_dir_all(&temp_dir);
                                return Err(err);
                            }
                        }
                    }
                }
                let res = create_multipage_searchable_pdf(&page_inputs, &output_path);
                let _ = std::fs::remove_dir_all(&temp_dir);
                Ok(CommandResult::SearchablePdf(res?))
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
                overwrite,
            } => {
                ensure_output_target_safe(&output_path, overwrite, Some(&path))?;
                Ok(CommandResult::PdfRedact(redact_pdf(
                    &path,
                    &output_path,
                    &redactions,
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
                None,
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
                None,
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
                None,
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
            } => Ok(CommandResult::Batch(process_hot_folder(
                self,
                &inbox_dir,
                output_dir.as_deref(),
                &engine,
                create_searchable_pdf,
                organize,
                move_processed,
            )?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_command_reports_version_and_engines() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::SystemStatus)?;
        if let CommandResult::Status {
            app,
            available_engines,
            total_engines,
            ..
        } = res
        {
            assert_eq!(app, "ocrcraft");
            assert!(available_engines >= 1);
            assert!(total_engines >= 4);
        }
        Ok(())
    }

    #[test]
    fn ocr_process_rejects_traversal_and_unimplemented_engines() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let bad = eng.dispatch(Command::OcrProcess {
            path: "../secret.png".to_string(),
            engine: "demo".to_string(),
        });
        assert!(matches!(bad, Err(CoreError::InvalidParameter(_))));

        let tmp = std::env::temp_dir().join(format!("ocrcraft_unimpl_{}.png", std::process::id()));
        let _ = std::fs::write(&tmp, b"stub");
        let unimpl = eng.dispatch(Command::OcrProcess {
            path: tmp.to_string_lossy().into_owned(),
            engine: "onnx-indra".to_string(),
        });
        let _ = std::fs::remove_file(&tmp);
        assert!(matches!(unimpl, Err(CoreError::NotImplemented(_))));
        Ok(())
    }

    #[test]
    fn ocr_process_demo_oracle_is_deterministic() -> Result<(), CoreError> {
        let tmp = std::env::temp_dir().join(format!("ocrcraft_demo_{}.png", std::process::id()));
        let _ = std::fs::write(&tmp, b"stub");
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::OcrProcess {
            path: tmp.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
        })?;
        let _ = std::fs::remove_file(&tmp);
        if let CommandResult::Ocr {
            text,
            deterministic_demo,
            ..
        } = res
        {
            assert!(deterministic_demo);
            assert!(text.contains("ocrcraft_demo_"));
        }
        Ok(())
    }

    #[test]
    fn corpus_register_and_fts5_search_roundtrip() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        eng.dispatch(Command::CorpusRegister {
            title: "Vienna Tax Receipt".to_string(),
            source_path: "receipt.png".to_string(),
            ocr_text: "Total EUR 42.00".to_string(),
            engine: "demo".to_string(),
            tags: vec!["tax".to_string()],
        })?;

        let found = eng.dispatch(Command::CorpusSearch {
            query: "vienna".to_string(),
        })?;
        if let CommandResult::CorpusItems { documents } = found {
            assert_eq!(documents.len(), 1);
            assert_eq!(documents[0].title, "Vienna Tax Receipt");
        }
        Ok(())
    }

    #[test]
    fn corpus_rejects_empty_title() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::CorpusRegister {
            title: "   ".to_string(),
            source_path: "a.png".to_string(),
            ocr_text: "hello".to_string(),
            engine: "demo".to_string(),
            tags: Vec::new(),
        });
        assert!(matches!(res, Err(CoreError::InvalidParameter(_))));
        Ok(())
    }

    #[test]
    fn scan_list_returns_structured_inventory() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::ScanList)?;
        if let CommandResult::Scanners(inv) = res {
            assert!(!inv.supported_protocols.is_empty());
        }
        Ok(())
    }

    #[test]
    fn persistent_sqlite_corpus_survives_reopen() -> Result<(), CoreError> {
        let db = std::env::temp_dir().join(format!("ocrcraft_persist_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        {
            let mut eng = OcrCraftEngine::open_persistent(&db)?;
            eng.dispatch(Command::CorpusRegister {
                title: "Persistent Contract".to_string(),
                source_path: "contract.pdf".to_string(),
                ocr_text: "Signed in Vienna".to_string(),
                engine: "winrt".to_string(),
                tags: vec!["legal".to_string()],
            })?;
        }
        {
            let mut eng = OcrCraftEngine::open_persistent(&db)?;
            let res = eng.dispatch(Command::CorpusSearch {
                query: "contract".to_string(),
            })?;
            if let CommandResult::CorpusItems { documents } = res {
                assert_eq!(documents.len(), 1);
            }
        }
        let _ = std::fs::remove_file(&db);
        Ok(())
    }

    #[test]
    fn image_commands_reject_missing_and_traversal_paths() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        assert!(matches!(
            eng.dispatch(Command::ImageRotate {
                path: "../evil.png".to_string(),
                degrees: 90,
            }),
            Err(CoreError::InvalidParameter(_))
        ));
        assert!(matches!(
            eng.dispatch(Command::ImageCheckBlank {
                path: "nonexistent_12345.png".to_string(),
                ink_threshold: 0.005,
            }),
            Err(CoreError::NotFound(_))
        ));
        Ok(())
    }

    #[test]
    fn auto_engine_never_falls_back_to_demo() {
        let err = resolve_auto_engine(false, false, false);
        assert!(matches!(err, Err(CoreError::NotImplemented(_))));
        assert_eq!(resolve_auto_engine(true, false, false).ok(), Some("winrt"));
        // R1: cloud keys must NEVER cause `auto` to silently upload private documents.
        assert!(matches!(
            resolve_auto_engine(false, true, false),
            Err(CoreError::NotImplemented(_))
        ));
        assert!(matches!(
            resolve_auto_engine(false, false, true),
            Err(CoreError::NotImplemented(_))
        ));
    }

    #[test]
    fn ocr_process_rejects_missing_file_even_for_demo() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::OcrProcess {
            path: "definitely_does_not_exist_99999.png".to_string(),
            engine: "demo".to_string(),
        });
        assert!(matches!(res, Err(CoreError::NotFound(_))));
        Ok(())
    }

    #[test]
    fn ocr_confidence_is_none_when_engine_does_not_supply_it() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_conf_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("c.png");
        assert!(
            image::RgbImage::from_pixel(32, 32, image::Rgb([255, 255, 255]))
                .save(&img_p)
                .is_ok()
        );
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::OcrProcess {
            path: img_p.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
        })?;
        let val = serde_json::to_value(&res)
            .map_err(|e| CoreError::Processing(format!("json err: {e}")))?;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            val.get("confidence").is_none_or(serde_json::Value::is_null),
            "confidence must not be an invented constant, got: {:?}",
            val.get("confidence")
        );
        Ok(())
    }

    #[test]
    fn ocr_process_rasterizes_real_pdf_via_hayro() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_pdf_hayro_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("src.png");
        let pdf_p = dir.join("scan.pdf");
        assert!(
            image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]))
                .save(&img_p)
                .is_ok()
        );
        crate::pdf::create_searchable_pdf(
            &img_p.to_string_lossy(),
            &pdf_p.to_string_lossy(),
            &[],
            "Hayro test",
        )?;

        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::OcrProcess {
            path: pdf_p.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
        })?;
        let _ = std::fs::remove_dir_all(&dir);
        if let CommandResult::Ocr {
            engine,
            source_path,
            text,
            ..
        } = res
        {
            assert_eq!(engine, "demo");
            assert!(source_path.ends_with("scan.pdf"));
            assert!(text.contains("page_0001.png"));
        }
        Ok(())
    }

    #[test]
    fn command_catalog_has_all_thirty_nine_commands() {
        let cat = command_catalog();
        assert_eq!(cat.len(), 39);
    }

    #[test]
    fn dispatch_pdf_create_searchable_accepts_pdf_and_multipage_batch() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_p1p2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let img1 = dir.join("p1.png");
        let img2 = dir.join("p2.png");
        assert!(
            image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]))
                .save(&img1)
                .is_ok()
        );
        assert!(
            image::RgbImage::from_pixel(120, 80, image::Rgb([240, 240, 240]))
                .save(&img2)
                .is_ok()
        );

        let mut eng = OcrCraftEngine::new()?;
        // P2: combine 2 images into 1 searchable PDF
        let multi_pdf = dir.join("multi.pdf");
        let r_multi = eng.dispatch(Command::PdfCreateSearchableBatch {
            image_paths: vec![
                img1.to_string_lossy().into_owned(),
                img2.to_string_lossy().into_owned(),
            ],
            output_path: multi_pdf.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
            overwrite: false,
        })?;
        if let CommandResult::SearchablePdf(rep) = r_multi {
            assert_eq!(rep.page_count, 2);
        }
        let insp = inspect_pdf(&multi_pdf.to_string_lossy())?;
        assert_eq!(insp.page_count, 2);

        // P1: pdf.create_searchable accepts a PDF input directly
        let re_ocr_pdf = dir.join("re_ocr.pdf");
        let r_p1 = eng.dispatch(Command::PdfCreateSearchable {
            image_path: multi_pdf.to_string_lossy().into_owned(),
            output_path: re_ocr_pdf.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
            overwrite: false,
        })?;
        if let CommandResult::SearchablePdf(rep) = r_p1 {
            assert_eq!(rep.page_count, 2);
        }

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn dispatch_export_rtf_roundtrip() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_disp_rtf_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let rtf_p = dir.join("doc.rtf");
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::ExportRtf {
            text: "# Heading\nBody line".to_string(),
            output_path: rtf_p.to_string_lossy().into_owned(),
            title: Some("Sample RTF".to_string()),
            overwrite: false,
        })?;
        assert!(matches!(res, CommandResult::Export(_)));
        assert!(rtf_p.is_file());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn dispatch_photo_pipeline_commands() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_disp_ph_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("neg.png");
        assert!(
            image::RgbImage::from_pixel(32, 32, image::Rgb([200, 120, 80]))
                .save(&img_p)
                .is_ok()
        );
        let mut eng = OcrCraftEngine::new()?;
        let r1 = eng.dispatch(Command::PhotoInvertNegative {
            path: img_p.to_string_lossy().into_owned(),
            color_mode: "bw".to_string(),
            gamma: 1.0,
        })?;
        assert!(matches!(r1, CommandResult::PhotoProcess(_)));
        let r2 = eng.dispatch(Command::PhotoDespeckle {
            path: img_p.to_string_lossy().into_owned(),
            radius: 1,
        })?;
        assert!(matches!(r2, CommandResult::PhotoProcess(_)));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn dispatch_batch_process_folder_empty_dir_returns_zero() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_disp_bat_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::BatchProcessFolder {
            inbox_dir: dir.to_string_lossy().into_owned(),
            output_dir: None,
            engine: "demo".to_string(),
            create_searchable_pdf: false,
            organize: false,
            move_processed: false,
        })?;
        if let CommandResult::Batch(rep) = res {
            assert_eq!(rep.processed_count, 0);
            assert_eq!(rep.failed_count, 0);
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn dispatch_organize_classify_returns_category() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::OrganizeClassify {
            title: "March Receipt".to_string(),
            text: "Kassenbon 2026-03-10 Subtotal EUR 19.99".to_string(),
        })?;
        if let CommandResult::Classification(cls) = res {
            assert_eq!(cls.category, "receipt");
            assert_eq!(cls.detected_amount.as_deref(), Some("EUR 19.99"));
        }
        Ok(())
    }

    #[test]
    fn dispatch_export_docx_and_xlsx_roundtrip() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_disp_exp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut eng = OcrCraftEngine::new()?;
        let r1 = eng.dispatch(Command::ExportDocx {
            text: "# Test\nHello world".to_string(),
            output_path: dir.join("a.docx").to_string_lossy().into_owned(),
            title: Some("Test".to_string()),
            overwrite: false,
        })?;
        assert!(matches!(r1, CommandResult::Export(_)));
        let r2 = eng.dispatch(Command::ExportXlsx {
            text: "| A | B |\n|---|---|\n| 1 | 2 |".to_string(),
            output_path: dir.join("a.xlsx").to_string_lossy().into_owned(),
            overwrite: false,
        })?;
        assert!(matches!(r2, CommandResult::Export(_)));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn dispatch_pdf_create_searchable_uses_demo_engine() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_disp_pdf_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("p.png");
        let pdf_p = dir.join("p.pdf");
        assert!(
            image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]))
                .save(&img_p)
                .is_ok()
        );

        let mut eng = OcrCraftEngine::new()?;
        let res = eng.dispatch(Command::PdfCreateSearchable {
            image_path: img_p.to_string_lossy().into_owned(),
            output_path: pdf_p.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
            overwrite: false,
        })?;
        assert!(matches!(res, CommandResult::SearchablePdf(_)));
        assert!(pdf_p.exists());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn all_output_path_commands_refuse_overwrite_by_default_and_redact_never_overwrites_source(
    ) -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_t2_ow_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;

        let img_p = dir.join("src.png");
        assert!(
            image::RgbImage::from_pixel(80, 60, image::Rgb([255, 255, 255]))
                .save(&img_p)
                .is_ok()
        );
        let mut eng = OcrCraftEngine::new()?;
        let src_pdf = dir.join("src.pdf");
        eng.dispatch(Command::PdfCreateSearchable {
            image_path: img_p.to_string_lossy().into_owned(),
            output_path: src_pdf.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
            overwrite: false,
        })?;

        let sentinel = b"DO_NOT_OVERWRITE_SENTINEL";
        let targets: Vec<std::path::PathBuf> = [
            "keep_spdf.pdf",
            "keep_batch.pdf",
            "keep_xfm.pdf",
            "keep_red.pdf",
            "keep.docx",
            "keep.rtf",
            "keep.xlsx",
            "keep.epub",
        ]
        .iter()
        .map(|name| {
            let p = dir.join(name);
            let _ = std::fs::write(&p, sentinel);
            p
        })
        .collect();

        let img_s = img_p.to_string_lossy().into_owned();
        let src_pdf_s = src_pdf.to_string_lossy().into_owned();
        let t_str = |i: usize| targets[i].to_string_lossy().into_owned();

        // 1-8: All 8 output_path commands refuse existing file when overwrite = false
        assert!(eng
            .dispatch(Command::PdfCreateSearchable {
                image_path: img_s.clone(),
                output_path: t_str(0),
                engine: "demo".to_string(),
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::PdfCreateSearchableBatch {
                image_paths: vec![img_s.clone()],
                output_path: t_str(1),
                engine: "demo".to_string(),
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::PdfTransform {
                path: src_pdf_s.clone(),
                output_path: t_str(2),
                plan: vec![PdfPageOp {
                    index: 0,
                    rotation: 0
                }],
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::PdfRedact {
                path: src_pdf_s.clone(),
                output_path: t_str(3),
                redactions: vec![PdfRedactionBox {
                    page_index: 0,
                    rect: [0.1, 0.1, 0.5, 0.5]
                }],
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::ExportDocx {
                text: "Hello".to_string(),
                output_path: t_str(4),
                title: None,
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::ExportRtf {
                text: "Hello".to_string(),
                output_path: t_str(5),
                title: None,
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::ExportXlsx {
                text: "A\tB".to_string(),
                output_path: t_str(6),
                overwrite: false,
            })
            .is_err());
        assert!(eng
            .dispatch(Command::ExportEpub {
                title: "T".to_string(),
                author: "A".to_string(),
                chapters: vec![EpubChapter {
                    title: "C1".to_string(),
                    text: "Body".to_string()
                }],
                output_path: t_str(7),
                overwrite: false,
            })
            .is_err());

        for p in &targets {
            let bytes = std::fs::read(p)
                .map_err(|e| CoreError::Processing(format!("read sentinel: {e}")))?;
            assert_eq!(bytes, sentinel, "sentinel file must remain untouched");
        }

        // pdf.redact must ALWAYS refuse overwriting its own source even with overwrite = true
        assert!(eng
            .dispatch(Command::PdfRedact {
                path: src_pdf_s.clone(),
                output_path: src_pdf_s.clone(),
                redactions: vec![PdfRedactionBox {
                    page_index: 0,
                    rect: [0.1, 0.1, 0.5, 0.5]
                }],
                overwrite: true,
            })
            .is_err());

        // Passing overwrite = true succeeds on a distinct target
        eng.dispatch(Command::ExportDocx {
            text: "Replaced".to_string(),
            output_path: t_str(4),
            title: None,
            overwrite: true,
        })?;
        let new_bytes = std::fs::read(&targets[4])
            .map_err(|e| CoreError::Processing(format!("read replaced: {e}")))?;
        assert_ne!(new_bytes, sentinel);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
