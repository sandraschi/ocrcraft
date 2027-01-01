use serde::{Deserialize, Serialize};

use crate::batch::BatchReport;
use crate::corpus::CorpusDocument;
use crate::deskew::DeskewReport;
use crate::diff::DiffReport;
use crate::escl::{EsclCapabilities, EsclCaptureReport};
use crate::export::{EpubChapter, ExportReport};
use crate::film::FilmScannerInventory;
use crate::imaging::{BlankPageReport, CleanShadowReport, RotateReport, SplitSpreadReport};
use crate::ocr_winrt::{OcrLanguage, OcrWordBox};
use crate::organizer::{ClassificationReport, FileOrganizeReport};
use crate::pdf::{
    PdfInspectReport, PdfPageOp, PdfRedactReport, PdfRedactionBox, PdfTransformReport,
    SearchablePdfReport,
};
use crate::photo::{BedSplitReport, PhotoCraftHandoffReport, PhotoProcessReport};
use crate::scanner::{PhotocopyReport, ScanCaptureReport, ScannerInventory};
use crate::shoebox::ShoeboxReport;
use crate::wikicraft_bridge::{WikiPublishReport, WikiSearchReport};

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
        /// Tag such as "de"; without it the languages of the Windows user are taken.
        #[serde(default)]
        language: Option<String>,
    },
    #[serde(rename = "ocr.languages")]
    OcrLanguages,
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
        language: Option<String>,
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
        language: Option<String>,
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
        #[serde(default = "default_redact_dpi")]
        dpi: u32,
        #[serde(default = "default_true")]
        keep_unredacted_searchable: bool,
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
        #[serde(default)]
        language: Option<String>,
    },
    #[serde(rename = "image.deskew")]
    ImageDeskew {
        path: String,
        #[serde(default = "default_max_deskew_angle")]
        max_angle_deg: f32,
    },
    #[serde(rename = "shoebox.process")]
    ShoeboxProcess {
        input_paths: Vec<String>,
        output_dir: String,
        #[serde(default = "default_engine")]
        engine: String,
        #[serde(default)]
        language: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        overwrite: bool,
    },
    #[serde(rename = "film.list")]
    FilmList {
        #[serde(default)]
        include_mock: bool,
    },
}

fn default_max_deskew_angle() -> f32 {
    12.0
}

fn default_true() -> bool {
    true
}

fn default_redact_dpi() -> u32 {
    150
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
        /// Places in pixels of the given picture. Only filled for documents with one page.
        words: Vec<OcrWordBox>,
        language: String,
        confidence: Option<f32>,
        deterministic_demo: bool,
        page_count: usize,
        /// For one page: it must be turned clockwise by so many degrees to stand upright.
        rotation: u16,
        /// False if nothing was found or the result looks like noise.
        readable: bool,
        warnings: Vec<String>,
    },
    OcrLanguages {
        languages: Vec<OcrLanguage>,
        /// Used when no language is given.
        default_language: Option<String>,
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
    Deskew(DeskewReport),
    Shoebox(ShoeboxReport),
    FilmInventory(FilmScannerInventory),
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
            description: "Read all text of a picture, multi-page TIFF or PDF; turned pages are recognized, and warnings say when the result cannot be trusted".to_string(),
        },
        CommandSpec {
            id: "ocr.languages".to_string(),
            description: "List the languages that the Windows reader can read on this PC"
                .to_string(),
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
                "Irreversibly burn solid black redaction boxes into PDF pages (150 or 300 DPI; strips text on redacted pages while keeping unredacted pages searchable by default)"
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
        CommandSpec {
            id: "image.deskew".to_string(),
            description:
                "Detect and straighten small-angle slant on a scanned page image while preserving DPI"
                    .to_string(),
        },
        CommandSpec {
            id: "shoebox.process".to_string(),
            description:
                "Turn a pile of receipt scans or PDFs into one searchable PDF plus an Excel ledger with date, shop, amount, and scan links"
                    .to_string(),
        },
        CommandSpec {
            id: "film.list".to_string(),
            description:
                "Check Plustek OpticFilm driver readiness and list detected or mock film scanners (Slice 1)"
                    .to_string(),
        },
    ]
}
