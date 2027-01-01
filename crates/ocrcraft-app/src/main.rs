#![forbid(unsafe_code)]
// The installed app has no console window behind it; debug builds keep theirs for messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

mod chat_dock;
mod check_ui;
mod corpus_ui;
mod help;
mod i18n;
mod llm_chat;
mod pdf_ui;
mod photo_repair;
mod photo_ui;
mod prefs;
mod scan_desk;
mod scan_ui;
mod table_layout;
mod theme;
mod watch_ui;
mod welcome;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use ocrcraft_core::corpus::CorpusDocument;
use ocrcraft_core::ocr_winrt::OcrLanguage;
use ocrcraft_core::page_images::page_images;
use ocrcraft_core::page_text::save_upright;
use ocrcraft_core::{Command, CommandResult, OcrCraftEngine};

use craft_biz_ui::i18n::{locale_selector, AppLocale, LocaleState};

use crate::chat_dock::{ChatDockAction, ChatDockState};
use crate::corpus_ui::{CorpusAction, CorpusUiState};
use crate::help::{HelpState, HelpTab};
use crate::i18n::{Catalog, Locale};
use crate::llm_chat::{list_ollama_models, stream_ollama_chat, ChatMessage};
use crate::prefs::{default_prefs_path, load_prefs, save_prefs, AppPrefs};
use crate::scan_desk::{PageCard, PagePile, PhotoKind, ScanDesk};
use crate::theme::{
    error_color, name_control, paint_backdrop, skin_card, skin_settings_card,
    skin_toolbar_controls, status_led, NavLayout, SkinId, SkinState,
};
use crate::welcome::{draw_ocrcraft_emblem, draw_welcome_screen, WelcomeAction, WelcomeReadiness};

struct LogEntry {
    time: String,
    level: &'static str,
    message: String,
}

enum BgResult {
    StartupProbe {
        avail_engines: usize,
        languages: Vec<OcrLanguage>,
        scanner_count: usize,
        corpus_count: usize,
    },
    OcrDone {
        page_id: u64,
        /// Copy of a page that was read lying on its side, turned upright.
        upright: Option<PathBuf>,
        res: Result<CommandResult, String>,
    },
    ScanDone {
        desk: ScanDesk,
        res: Result<CommandResult, String>,
    },
    PhotocopyDone(Result<CommandResult, String>),
    PhotoDone {
        page_id: u64,
        res: Result<CommandResult, String>,
    },
    /// Finished pictures, total and the current file name.
    FolderProgress(usize, usize, String),
    FolderDone(Result<photo_repair::RepairReport, String>),
    BatchDone(Result<CommandResult, String>),
    /// Watched folder: number of the watch and what happened.
    Watch(u64, watch_ui::WatchMsg),
    PagesOpened {
        desk: ScanDesk,
        stem: String,
        res: Result<Vec<PathBuf>, String>,
    },
    MultiPdfDone(Result<CommandResult, String>),
    Check(check_ui::CheckMsg),
    /// PDF Studio: number of the opened file and what happened.
    Pdf(u64, pdf_ui::PdfMsg),
    OllamaModels(Result<Vec<String>, String>),
    ChatChunk(String),
    ChatDone(Result<(), String>),
}

/// Upright copies are kept, as documents in the depot point to them.
fn upright_folder() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("ocrcraft").join("pages")
}

fn open_worker_engine() -> Result<OcrCraftEngine, String> {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let db = PathBuf::from(base).join("ocrcraft").join("corpus.db");
        if let Ok(eng) = OcrCraftEngine::open_persistent(&db) {
            return Ok(eng);
        }
    }
    OcrCraftEngine::new().map_err(|e| e.to_string())
}

/// A page that was read lying on its side is shown upright from now on: a turned copy among
/// the app's own files takes its place, with the places of its words. The scan is not changed.
fn upright_copy(
    done: &mut CommandResult,
    folder: &Path,
    page_id: u64,
) -> Result<Option<PathBuf>, String> {
    let CommandResult::Ocr {
        source_path,
        rotation,
        words,
        ..
    } = done
    else {
        return Ok(None);
    };
    if *rotation == 0 {
        return Ok(None);
    }
    let source = Path::new(source_path.as_str());
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let time = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let name = format!("{stem}_upright_{time}_{page_id}.png");
    let copy = folder.join(name);
    save_upright(source, *rotation, words, &copy).map_err(|e| e.to_string())?;
    Ok(Some(copy))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Scan(ScanDesk),
    PdfStudio,
    Compare,
    Corpus,
    Chat,
    Log,
    Settings,
}

/// Sidebar order: scan pages, then what was scanned, then everything else.
const NAV_ITEMS: [(ActiveView, &str, &str); 9] = [
    (ActiveView::Scan(ScanDesk::Doc), "DO", "ui.nav.doc_scan"),
    (ActiveView::Scan(ScanDesk::Book), "BK", "ui.nav.book_scan"),
    (ActiveView::Scan(ScanDesk::Photo), "PH", "ui.nav.photo_scan"),
    (ActiveView::Corpus, "DB", "ui.nav.corpus"),
    (ActiveView::PdfStudio, "PD", "ui.nav.pdf"),
    (ActiveView::Compare, "DF", "ui.nav.compare"),
    (ActiveView::Chat, "AI", "ui.nav.chat"),
    (ActiveView::Log, "LG", "ui.nav.log"),
    (ActiveView::Settings, "ST", "ui.nav.settings"),
];

struct OcrCraftApp {
    engine: OcrCraftEngine,
    prefs: AppPrefs,
    locale: Locale,
    locale_state: LocaleState,
    catalog: Catalog,
    show_welcome: bool,
    active_view: ActiveView,
    selected_engine: String,
    /// Languages that Windows can read on this PC.
    ocr_languages: Vec<OcrLanguage>,
    /// The scan page in use, or the last one used while another view is open.
    desk: ScanDesk,
    photo_kind: PhotoKind,
    photo: photo_ui::PhotoState,
    pdf: pdf_ui::PdfStudio,
    check: check_ui::TextCheck,
    watch: watch_ui::WatchState,
    piles: [PagePile; 3],
    scanning: bool,
    ocr_pending: usize,
    corpus_ui: CorpusUiState,
    next_page_id: u64,
    scanner_count: usize,
    cached_avail_engines: usize,
    cached_corpus_count: usize,
    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,
    busy_label: Option<String>,
    probe_done: bool,
    skin: SkinState,
    help: HelpState,
    chat_dock: ChatDockState,
    ollama_models: Vec<String>,
    logs: Vec<LogEntry>,
    left_diff: String,
    right_diff: String,
    diff_output: String,
    last_status: String,
}

impl OcrCraftApp {
    fn new() -> Result<Self, ocrcraft_core::CoreError> {
        let engine = if let Ok(base) = std::env::var("LOCALAPPDATA") {
            let db = PathBuf::from(base).join("ocrcraft").join("corpus.db");
            OcrCraftEngine::open_persistent(&db).or_else(|_| OcrCraftEngine::new())?
        } else {
            OcrCraftEngine::new()?
        };

        let prefs = load_prefs(default_prefs_path().as_deref());
        let app = Self::with_state(engine, prefs);

        // A2: probe engines, scanners, and corpus count ONCE in background (zero per-frame stalls)
        let probe_tx = app.bg_tx.clone();
        std::thread::spawn(move || {
            if let Ok(mut eng) = open_worker_engine() {
                let avail_engines = eng.engines().iter().filter(|e| e.available).count();
                let scanner_count = match eng.dispatch(Command::ScanList) {
                    Ok(CommandResult::Scanners(inv)) => inv.devices.len(),
                    _ => 0,
                };
                let corpus_count = match eng.dispatch(Command::CorpusList) {
                    Ok(CommandResult::CorpusItems { documents }) => documents.len(),
                    _ => 0,
                };
                let _ = probe_tx.send(BgResult::StartupProbe {
                    avail_engines,
                    languages: ocrcraft_core::ocr_winrt::ocr_languages(),
                    scanner_count,
                    corpus_count,
                });
            }
        });

        Ok(app)
    }

    fn with_state(engine: OcrCraftEngine, prefs: AppPrefs) -> Self {
        let mut locale_state = LocaleState::load("ocrcraft");
        let locale = if prefs.locale != "en" {
            let loc = Locale::from_code(&prefs.locale);
            locale_state.locale = AppLocale::from_code(loc.code());
            loc
        } else {
            Locale::from_code(locale_state.locale.code())
        };
        let show_welcome = prefs.show_welcome_on_startup;
        let selected_engine = prefs.default_engine.clone();
        let chat_dock = ChatDockState::new(prefs.chat_dock_open, &prefs.chat_personality);
        let (bg_tx, bg_rx) = mpsc::channel();
        let mut app = Self {
            engine,
            prefs,
            locale,
            locale_state,
            catalog: Catalog::load(locale),
            show_welcome,
            active_view: ActiveView::Scan(ScanDesk::Doc),
            selected_engine,
            ocr_languages: Vec::new(),
            desk: ScanDesk::Doc,
            photo_kind: PhotoKind::Prints,
            photo: photo_ui::PhotoState::default(),
            pdf: pdf_ui::PdfStudio::default(),
            check: check_ui::TextCheck::default(),
            watch: watch_ui::WatchState::default(),
            piles: Default::default(),
            scanning: false,
            ocr_pending: 0,
            corpus_ui: CorpusUiState::default(),
            next_page_id: 1,
            scanner_count: 0,
            cached_avail_engines: 0,
            cached_corpus_count: 0,
            bg_tx,
            bg_rx,
            busy_label: None,
            probe_done: false,
            skin: SkinState::load("ocrcraft"),
            help: HelpState::default(),
            chat_dock,
            ollama_models: Vec::new(),
            logs: Vec::new(),
            left_diff: String::new(),
            right_diff: String::new(),
            diff_output: String::new(),
            last_status: String::new(),
        };
        app.push_log("INFO", "OCRCraft started");
        app
    }

    fn pile(&self) -> &PagePile {
        &self.piles[self.desk.index()]
    }

    fn pile_mut(&mut self) -> &mut PagePile {
        &mut self.piles[self.desk.index()]
    }

    fn show_desk(&mut self, desk: ScanDesk) {
        self.show_view(ActiveView::Scan(desk));
    }

    fn show_view(&mut self, view: ActiveView) {
        if let ActiveView::Scan(desk) = view {
            self.desk = desk;
        }
        self.active_view = view;
    }

    fn push_log(&mut self, level: &'static str, message: impl Into<String>) {
        let msg = message.into();
        self.last_status = msg.clone();
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        self.logs.push(LogEntry {
            time,
            level,
            message: msg,
        });
        if self.logs.len() > 200 {
            self.logs.remove(0);
        }
    }

    fn persist_prefs(&self) {
        save_prefs(default_prefs_path().as_deref(), &self.prefs);
    }

    fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
        self.locale_state
            .select(AppLocale::from_code(locale.code()));
        self.catalog = Catalog::load(locale);
        self.prefs.locale = locale.code().to_string();
        self.persist_prefs();
    }

    fn spawn_chat_message(&mut self, ctx: &egui::Context, prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() || self.chat_dock.streaming {
            return;
        }
        let doc_context = self
            .pile()
            .active()
            .map(|p| p.ocr_text.clone())
            .unwrap_or_default();
        let history = self.chat_dock.messages.clone();
        self.chat_dock.messages.push(ChatMessage {
            role: "user".to_string(),
            content: trimmed.clone(),
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
        });
        self.chat_dock.streaming = true;
        self.chat_dock.streaming_buf.clear();
        self.chat_dock.last_error = None;
        self.chat_dock.cancel.store(false, Ordering::Relaxed);

        let host = self.prefs.ollama_host.clone();
        let model = self.prefs.ollama_model.clone();
        let personality = self.chat_dock.personality;
        let cancel = self.chat_dock.cancel.clone();
        self.push_log(
            "INFO",
            format!("Chat ({}) -> {model}: {trimmed}", personality.label()),
        );
        let tx = self.bg_tx.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = stream_ollama_chat(
                &host,
                &model,
                personality,
                &doc_context,
                &history,
                &trimmed,
                cancel,
                |chunk| {
                    let _ = tx.send(BgResult::ChatChunk(chunk.to_string()));
                    repaint_ctx.request_repaint();
                },
            );
            let _ = tx.send(BgResult::ChatDone(res));
            repaint_ctx.request_repaint();
        });
    }

    fn spawn_test_ollama(&mut self) {
        let host = self.prefs.ollama_host.clone();
        self.busy_label = Some(format!("Probing Ollama at {host}..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = list_ollama_models(&host);
            let _ = tx.send(BgResult::OllamaModels(res));
        });
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgResult::StartupProbe {
                    avail_engines,
                    languages,
                    scanner_count,
                    corpus_count,
                } => {
                    self.ocr_languages = languages;
                    self.cached_avail_engines = avail_engines;
                    self.scanner_count = scanner_count;
                    self.cached_corpus_count = corpus_count;
                    self.probe_done = true;
                }
                BgResult::OcrDone {
                    page_id,
                    upright,
                    res,
                } => {
                    self.ocr_pending = self.ocr_pending.saturating_sub(1);
                    if self.ocr_pending == 0 && !self.scanning {
                        self.busy_label = None;
                    }
                    match res {
                        Ok(CommandResult::Ocr {
                            text,
                            engine,
                            words,
                            source_path,
                            readable,
                            warnings,
                            ..
                        }) => {
                            let count = words.len();
                            let mut name = String::new();
                            if let Some(p) = self
                                .piles
                                .iter_mut()
                                .flat_map(|pile| pile.pages.iter_mut())
                                .find(|p| p.id == page_id)
                            {
                                // Places only fit the picture that was read.
                                let same = p.path_or_label() == source_path;
                                let words = if same { words } else { Vec::new() };
                                p.set_text(text, words, engine.clone());
                                p.notes.clone_from(&warnings);
                                if let (true, Some(file)) = (same, upright) {
                                    p.texture = Self::load_texture(ctx, &file, p.id);
                                    p.file_path = Some(file);
                                }
                                name.clone_from(&p.label);
                            }
                            for warning in &warnings {
                                self.push_log("WARN", format!("{name}: {warning}"));
                            }
                            if readable {
                                self.last_status =
                                    format!("OCR complete via {engine} ({count} words)");
                            }
                        }
                        Err(err) => self.push_log("ERR", err),
                        Ok(_) => {}
                    }
                }
                BgResult::ScanDone { desk, res } => {
                    self.scanning = false;
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::ScanCapture(rep)) => {
                            let mut new_pages = Vec::new();
                            for f in &rep.files {
                                if desk.splits_spreads(&self.prefs) {
                                    match self.split_spread_paths(f) {
                                        Ok(halves) => {
                                            new_pages.extend(halves);
                                            continue;
                                        }
                                        Err(err) => self.push_log(
                                            "WARN",
                                            format!("Auto-split failed for {f}: {err}"),
                                        ),
                                    }
                                }
                                new_pages.push(PathBuf::from(f));
                            }
                            let added_count = new_pages.len();
                            let first_new_id = self.next_page_id;
                            for page in new_pages {
                                self.add_page_from_path(ctx, desk, page);
                            }
                            let warn_suffix = if rep.warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", rep.warnings.join("; "))
                            };
                            if added_count == 0 {
                                self.push_log(
                                    "WARN",
                                    format!(
                                        "Scan finished with 0 files reported in {}{}",
                                        rep.output_dir, warn_suffix
                                    ),
                                );
                            } else {
                                self.show_welcome = false;
                                self.show_desk(desk);
                                self.push_log(
                                    "INFO",
                                    format!(
                                        "Scanned {} page(s) ({}, duplex={}) -> {}{}",
                                        added_count,
                                        rep.source,
                                        rep.duplex,
                                        rep.output_dir,
                                        warn_suffix
                                    ),
                                );
                                if self.prefs.auto_ocr_after_scan && desk.reads_text() {
                                    self.spawn_ocr(desk, |p| p.id >= first_new_id);
                                }
                            }
                        }
                        Err(err) => self.push_log("ERR", format!("Scan failed: {err}")),
                        Ok(_) => {}
                    }
                }
                BgResult::PhotocopyDone(res) => {
                    self.scanning = false;
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Photocopy(rep)) => {
                            for f in &rep.files {
                                self.add_page_from_path(ctx, ScanDesk::Doc, PathBuf::from(f));
                            }
                            if !rep.files.is_empty() {
                                self.show_welcome = false;
                                self.show_desk(ScanDesk::Doc);
                            }
                            let warn_suffix = if rep.warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", rep.warnings.join("; "))
                            };
                            self.push_log(
                                "INFO",
                                format!(
                                    "Photocopy: scanned {} page(s), started {} print job(s){}",
                                    rep.files.len(),
                                    rep.jobs_started,
                                    warn_suffix
                                ),
                            );
                        }
                        Err(err) => self.push_log("ERR", format!("Photocopy failed: {err}")),
                        Ok(_) => {}
                    }
                }
                BgResult::PhotoDone { page_id, res } => self.photo_done(ctx, page_id, res),
                BgResult::FolderProgress(done, total, name) => {
                    self.photo.folder_progress = Some((done, total, name));
                }
                BgResult::FolderDone(res) => self.folder_done(res),
                BgResult::Pdf(file_no, msg) => self.pdf_message(ctx, file_no, msg),
                BgResult::BatchDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Batch(rep)) => {
                            self.corpus_changed();
                            for item in rep.items.iter().filter(|i| i.status != "ok") {
                                let why = item.error.iter().chain(&item.warnings);
                                let why: Vec<&str> = why.map(String::as_str).collect();
                                let line = format!("{}: {}", item.source_file, why.join("; "));
                                self.push_log("WARN", line);
                            }
                            self.last_status = format!(
                                "Hot Folder: {} processed, {} without usable text (left in the folder), {} failed, {} skipped -> {}",
                                rep.processed_count,
                                rep.review_count,
                                rep.failed_count,
                                rep.skipped_count,
                                rep.output_dir
                            );
                        }
                        Err(err) => self.last_status = err,
                        Ok(_) => {}
                    }
                }
                BgResult::PagesOpened { desk, stem, res } => {
                    self.busy_label = None;
                    match res {
                        Ok(rendered_pages) => {
                            let count = rendered_pages.len();
                            for (idx, png_path) in rendered_pages.into_iter().enumerate() {
                                let mut card = self.new_card(ctx, png_path);
                                if count > 1 {
                                    card.label = format!("{stem} p.{}", idx + 1);
                                }
                                self.piles[desk.index()].push(card);
                            }
                            self.last_status = format!("Opened {count} page(s) of {stem}");
                        }
                        Err(err) => self.push_log("ERR", format!("{stem}: {err}")),
                    }
                }
                BgResult::Check(msg) => self.finish_check(msg),
                BgResult::Watch(run, msg) => self.watch_message(run, msg),
                BgResult::MultiPdfDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::SearchablePdf(rep)) => {
                            self.push_log(
                                "INFO",
                                format!(
                                    "Searchable PDF ({} page(s), {} spans) -> {}",
                                    rep.page_count, rep.aligned_spans, rep.output_path
                                ),
                            );
                        }
                        Err(err) => self.push_log("ERR", err),
                        Ok(_) => {}
                    }
                }
                BgResult::OllamaModels(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(models) => {
                            let count = models.len();
                            self.ollama_models = models;
                            self.push_log("INFO", format!("Ollama connected: {count} model(s)"));
                        }
                        Err(err) => self.push_log("ERR", err),
                    }
                }
                BgResult::ChatChunk(chunk) => {
                    self.chat_dock.push_stream_chunk(&chunk);
                }
                BgResult::ChatDone(res) => match res {
                    Ok(()) => {
                        self.chat_dock.finish_stream(None);
                        self.push_log("INFO", "AI Chat stream finished");
                    }
                    Err(err) => {
                        self.chat_dock.finish_stream(Some(err.clone()));
                        self.push_log("ERR", err);
                    }
                },
            }
        }
        if self.busy_label.is_some()
            || self.scanning
            || self.ocr_pending > 0
            || self.photo.busy
            || self.pdf.busy()
            || self.photo.folder_progress.is_some()
            || self.chat_dock.streaming
        {
            ctx.request_repaint();
        }
    }

    fn spawn_ocr_active_page(&mut self) {
        if let Some(id) = self.pile().active().map(|p| p.id) {
            self.spawn_ocr(self.desk, |p| p.id == id);
        }
    }

    /// Read the text of the chosen pages, one after the other, in the background.
    fn spawn_ocr(&mut self, desk: ScanDesk, choose: impl Fn(&PageCard) -> bool) {
        let jobs: Vec<(u64, String)> = self.piles[desk.index()]
            .pages
            .iter()
            .filter(|p| choose(p))
            .map(|p| (p.id, p.path_or_label()))
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.ocr_pending += jobs.len();
        let engine_name = self.selected_engine.clone();
        let language = self.ocr_language();
        self.busy_label = Some(format!("Running OCR ({engine_name})..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            for (page_id, path) in jobs {
                let command = Command::OcrProcess {
                    path,
                    engine: engine_name.clone(),
                    language: language.clone(),
                };
                let mut res = open_worker_engine()
                    .and_then(|mut eng| eng.dispatch(command).map_err(|e| e.to_string()));
                let upright = match &mut res {
                    Ok(done) => match upright_copy(done, &upright_folder(), page_id) {
                        Ok(copy) => copy,
                        Err(err) => {
                            res = Err(err);
                            None
                        }
                    },
                    Err(_) => None,
                };
                let _ = tx.send(BgResult::OcrDone {
                    page_id,
                    upright,
                    res,
                });
            }
        });
    }

    fn refresh_corpus(&mut self) {
        if let Err(err) = self.corpus_ui.reload(self.engine.corpus()) {
            self.push_log("ERR", err.to_string());
        }
        self.cached_corpus_count = self.engine.corpus().len();
    }

    /// Documents were added elsewhere: update the count, reload the list when it is next shown.
    fn corpus_changed(&mut self) {
        self.corpus_ui.loaded = false;
        self.cached_corpus_count = self.engine.corpus().len();
    }

    fn load_texture(ctx: &egui::Context, path: &PathBuf, id: u64) -> Option<egui::TextureHandle> {
        let img = image::open(path).ok()?;
        let thumb = img.thumbnail(900, 900).to_rgba8();
        let size = [thumb.width() as usize, thumb.height() as usize];
        let color_img = egui::ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
        Some(ctx.load_texture(
            format!("page_tex_{id}"),
            color_img,
            egui::TextureOptions::LINEAR,
        ))
    }

    /// Add an image, or every page of a PDF or TIFF, to one scan page.
    fn add_page_from_path(&mut self, ctx: &egui::Context, desk: ScanDesk, path: PathBuf) {
        let has_pages = path.extension().is_some_and(|e| {
            ["pdf", "tif", "tiff"]
                .iter()
                .any(|p| e.eq_ignore_ascii_case(p))
        });
        if has_pages {
            let stem = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let out_dir = std::env::temp_dir().join(format!(
                "ocrcraft_ui_pdf_{}_{}",
                std::process::id(),
                self.next_page_id
            ));
            self.next_page_id = self.next_page_id.saturating_add(1);
            self.busy_label = Some(format!("Opening {stem}..."));
            let tx = self.bg_tx.clone();
            std::thread::spawn(move || {
                let res = page_images(&path, &out_dir).map_err(|e| e.to_string());
                let _ = tx.send(BgResult::PagesOpened { desk, stem, res });
            });
            return;
        }

        let card = self.new_card(ctx, path);
        self.piles[desk.index()].push(card);
    }

    fn new_card(&mut self, ctx: &egui::Context, path: PathBuf) -> PageCard {
        let id = self.next_page_id;
        self.next_page_id = self.next_page_id.saturating_add(1);
        PageCard {
            id,
            label: path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("page.png")
                .to_string(),
            texture: Self::load_texture(ctx, &path, id),
            before: None,
            file_path: Some(path),
            selected: false,
            ocr_text: String::new(),
            ocr_engine: None,
            checked: Default::default(),
            notes: Vec::new(),
        }
    }

    /// Open a depot document as a page of Doc Scan.
    fn open_from_depot(&mut self, ctx: &egui::Context, doc: CorpusDocument) {
        let path = PathBuf::from(&doc.source_path);
        let is_file = path.is_file();
        let mut card = self.new_card(ctx, path);
        if !is_file {
            card.file_path = None;
        }
        card.label = doc.title;
        card.ocr_text = doc.ocr_text;
        card.ocr_engine = Some(doc.engine);
        self.piles[ScanDesk::Doc.index()].push(card);
        self.desk = ScanDesk::Doc;
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        self.skin.apply_to_ctx(ctx);
    }

    fn handle_zoom(ctx: &egui::Context) {
        let scroll_y = ctx.input(|i| {
            if i.modifiers.ctrl || i.modifiers.command {
                i.smooth_scroll_delta.y
            } else {
                0.0
            }
        });
        if scroll_y.abs() > 0.0 {
            let step = if scroll_y > 0.0 {
                1.1_f32
            } else {
                1.0 / 1.1_f32
            };
            let next = (ctx.zoom_factor() * step).clamp(0.6, 2.5);
            ctx.set_zoom_factor(next);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.help.open_tab(HelpTab::Quickstart);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::B)) {
            self.prefs.nav_layout = self.prefs.nav_layout.toggle();
            self.persist_prefs();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::J)) {
            self.chat_dock.open = !self.chat_dock.open;
            self.prefs.chat_dock_open = self.chat_dock.open;
            self.persist_prefs();
        }
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::T,
            )
        }) {
            self.skin.toggle_daylight();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            if self.active_view == ActiveView::PdfStudio {
                self.pick_pdf(ctx);
            } else {
                self.pick_files(ctx);
            }
        }
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::S,
            )
        }) {
            self.trigger_hardware_scan();
        }
    }

    fn render_menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let palette = self.skin.palette();
        egui::Panel::top("menu_bar")
            .frame(
                egui::Frame::new()
                    .fill(palette.chassis)
                    .stroke(egui::Stroke::new(0.8, palette.card_border))
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    let menu_file = self.catalog.tr("menu.file").to_string();
                    let browse_lbl = self.catalog.tr("ui.scan.open_files").to_string();
                    let welcome_lbl = self.catalog.tr("menu.file.welcome").to_string();
                    let quit_lbl = self.catalog.tr("menu.file.quit").to_string();
                    ui.menu_button(menu_file, |ui| {
                        if ui.button(&browse_lbl).clicked() {
                            self.pick_files(&ctx);
                            ui.close();
                        }
                        if ui.button(&welcome_lbl).clicked() {
                            self.show_welcome = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&quit_lbl).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    ui.menu_button(self.catalog.tr("menu.edit").to_string(), |ui| {
                        if ui.button(self.catalog.tr("ui.action.clear_text")).clicked() {
                            if let Some(page) = self.pile_mut().active_mut() {
                                page.ocr_text.clear();
                                page.text_changed();
                            }
                            ui.close();
                        }
                        if ui
                            .button(self.catalog.tr("ui.action.remove_selected"))
                            .clicked()
                        {
                            self.pile_mut().remove_selected();
                            ui.close();
                        }
                    });
                    let menu_view = self.catalog.tr("menu.view").to_string();
                    let nav_lbl = self.catalog.tr("menu.view.nav_layout").to_string();
                    let zoom_lbl = self.catalog.tr("menu.view.zoom_reset").to_string();
                    let theme_lbl = self.catalog.tr("menu.view.theme").to_string();
                    let skin_sub_lbl = self.catalog.tr("ui.settings.theme").to_string();
                    ui.menu_button(menu_view, |ui| {
                        if ui.button(&nav_lbl).clicked() {
                            self.prefs.nav_layout = self.prefs.nav_layout.toggle();
                            self.persist_prefs();
                            ui.close();
                        }
                        if ui.button(&theme_lbl).clicked() {
                            self.skin.toggle_daylight();
                            ui.close();
                        }
                        ui.menu_button(&skin_sub_lbl, |ui| {
                            for skin_id in SkinId::ALL {
                                if ui
                                    .selectable_label(self.skin.skin == skin_id, skin_id.label())
                                    .clicked()
                                {
                                    self.skin.select(skin_id);
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if ui.button(&zoom_lbl).clicked() {
                            ctx.set_zoom_factor(1.0);
                            ui.close();
                        }
                    });
                    let menu_scan = self.catalog.tr("menu.scan").to_string();
                    let scan_btn = self.catalog.tr("ui.action.scan_page").to_string();
                    let copy_btn = self.catalog.tr("ui.action.photocopy").to_string();
                    ui.menu_button(menu_scan, |ui| {
                        if ui.button(&scan_btn).clicked() {
                            self.trigger_hardware_scan();
                            ui.close();
                        }
                        if ui.button(&copy_btn).clicked() {
                            self.trigger_photocopy();
                            ui.close();
                        }
                    });
                    let menu_doc = self.catalog.tr("menu.document").to_string();
                    let run_ocr_lbl = self.catalog.tr("ui.action.run_ocr").to_string();
                    ui.menu_button(menu_doc, |ui| {
                        if ui.button(&run_ocr_lbl).clicked() {
                            self.spawn_ocr_active_page();
                            ui.close();
                        }
                    });
                    let menu_exp = self.catalog.tr("menu.export").to_string();
                    let multi_pdf_lbl = self.catalog.tr("ui.action.export_multi_pdf").to_string();
                    ui.menu_button(menu_exp, |ui| {
                        if ui.button(&multi_pdf_lbl).clicked() {
                            self.export_searchable_pdf(true);
                            ui.close();
                        }
                    });
                    ui.menu_button(self.catalog.tr("menu.window").to_string(), |ui| {
                        for (view, _badge, key) in NAV_ITEMS {
                            if ui.button(self.catalog.tr(key)).clicked() {
                                self.show_view(view);
                                ui.close();
                            }
                        }
                    });
                    let help_center_lbl = self.catalog.tr("menu.help.center").to_string();
                    let help_keys_lbl = self.catalog.tr("menu.help.shortcuts").to_string();
                    let help_cmds_lbl = self.catalog.tr("menu.help.commands").to_string();
                    let help_welcome_lbl = self.catalog.tr("menu.file.welcome").to_string();
                    let help_about_lbl = self.catalog.tr("menu.help.about").to_string();
                    ui.menu_button(self.catalog.tr("menu.help").to_string(), |ui| {
                        if ui.button(&help_center_lbl).clicked() {
                            self.help.open_tab(HelpTab::Quickstart);
                            ui.close();
                        }
                        if ui.button(&help_keys_lbl).clicked() {
                            self.help.open_tab(HelpTab::Shortcuts);
                            ui.close();
                        }
                        if ui.button(&help_cmds_lbl).clicked() {
                            self.help.open_tab(HelpTab::Commands);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&help_welcome_lbl).clicked() {
                            self.show_welcome = true;
                            ui.close();
                        }
                        if ui.button(&help_about_lbl).clicked() {
                            self.help.open_tab(HelpTab::About);
                            ui.close();
                        }
                    });
                    if let Some(busy) = &self.busy_label {
                        ui.separator();
                        ui.spinner();
                        ui.small(busy);
                    }

                    // Right-aligned quick controls: Help, AI Chat Dock, Locale, Skin Toolbar, Nav Layout
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("?")
                            .on_hover_text(self.catalog.tr("menu.help.center"))
                            .clicked()
                        {
                            self.help.open_tab(HelpTab::Quickstart);
                        }
                        let chat_base = self.catalog.tr("ui.nav.chat");
                        let chat_tag = if self.chat_dock.open {
                            format!("{chat_base} *")
                        } else {
                            chat_base.to_string()
                        };
                        if ui
                            .small_button(chat_tag)
                            .on_hover_text(self.catalog.tr("ui.chat.toggle_dock"))
                            .clicked()
                        {
                            self.chat_dock.open = !self.chat_dock.open;
                            self.prefs.chat_dock_open = self.chat_dock.open;
                            self.persist_prefs();
                        }
                        if locale_selector(ui, "ocrcraft_top_locale", &mut self.locale_state.locale)
                        {
                            let picked = Locale::from_code(self.locale_state.locale.code());
                            self.set_locale(picked);
                        }
                        skin_toolbar_controls(ui, &mut self.skin);
                        let nav_tag = match self.prefs.nav_layout {
                            NavLayout::Sidebar => self.catalog.tr("ui.nav.topbar"),
                            NavLayout::Topbar => self.catalog.tr("ui.nav.sidebar"),
                        };
                        if ui
                            .small_button(nav_tag)
                            .on_hover_text(self.catalog.tr("menu.view.nav_layout"))
                            .clicked()
                        {
                            self.prefs.nav_layout = self.prefs.nav_layout.toggle();
                            self.persist_prefs();
                        }
                    });
                });
            });
    }

    fn render_nav(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();

        match self.prefs.nav_layout {
            NavLayout::Sidebar => {
                egui::Panel::left("nav_sidebar")
                    .resizable(false)
                    .exact_size(176.0)
                    .frame(
                        egui::Frame::new()
                            .fill(palette.chassis)
                            .stroke(egui::Stroke::new(0.8, palette.card_border))
                            .inner_margin(egui::Margin::same(10)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_ocrcraft_emblem(ui, &palette, egui::vec2(28.0, 28.0));
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new("OCRCraft")
                                        .size(15.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                ui.label(
                                    egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                        .size(10.5)
                                        .color(palette.text_secondary),
                                );
                            });
                        });
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(8.0);

                        for (view, badge, key) in NAV_ITEMS {
                            if matches!(view, ActiveView::Corpus | ActiveView::Chat) {
                                ui.separator();
                            }
                            let active = self.active_view == view;
                            let label = self.catalog.tr(key).to_string();
                            let fill = if active {
                                palette.card_fill
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let stroke = if active {
                                egui::Stroke::new(1.0, palette.accent_a)
                            } else {
                                egui::Stroke::NONE
                            };
                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_min_width(140.0);
                                    ui.horizontal(|ui| {
                                        if active {
                                            let (bar, _) = ui.allocate_exact_size(
                                                egui::vec2(3.0, 14.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(bar, 1.5, palette.accent_a);
                                        }
                                        ui.label(
                                            egui::RichText::new(badge)
                                                .monospace()
                                                .size(11.0)
                                                .color(if active {
                                                    palette.accent_a
                                                } else {
                                                    palette.text_secondary
                                                }),
                                        );
                                        ui.label(
                                            egui::RichText::new(&label).size(13.0).strong().color(
                                                if active {
                                                    palette.text_primary
                                                } else {
                                                    palette.text_secondary
                                                },
                                            ),
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::Button, true, active, &label)
                            });
                            if resp.clicked() {
                                self.show_view(view);
                            }
                            ui.add_space(3.0);
                        }

                        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                            if ui.button(self.catalog.tr("menu.help.center")).clicked() {
                                self.help.open_tab(HelpTab::Quickstart);
                            }
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                status_led(
                                    ui,
                                    if self.scanner_count > 0 {
                                        palette.accent_ok
                                    } else {
                                        palette.accent_warn
                                    },
                                );
                                ui.small(format!(
                                    "{}: {}",
                                    self.catalog.tr("ui.status.scanner"),
                                    self.scanner_count
                                ));
                            });
                            ui.horizontal(|ui| {
                                status_led(
                                    ui,
                                    if self.cached_avail_engines > 0 {
                                        palette.accent_ok
                                    } else {
                                        palette.accent_warn
                                    },
                                );
                                ui.small(format!(
                                    "{}: {}",
                                    self.catalog.tr("ui.status.engines"),
                                    self.cached_avail_engines
                                ));
                            });
                            ui.separator();
                        });
                    });
            }
            NavLayout::Topbar => {
                egui::Panel::top("nav_topbar")
                    .frame(
                        egui::Frame::new()
                            .fill(palette.chassis)
                            .stroke(egui::Stroke::new(0.8, palette.card_border))
                            .inner_margin(egui::Margin::symmetric(12, 6)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            draw_ocrcraft_emblem(ui, &palette, egui::vec2(22.0, 22.0));
                            ui.add_space(4.0);
                            for (view, _badge, key) in NAV_ITEMS {
                                let active = self.active_view == view;
                                let label = self.catalog.tr(key).to_string();
                                let btn = egui::Button::new(
                                    egui::RichText::new(&label).size(13.0).strong().color(
                                        if active {
                                            if palette.is_light {
                                                egui::Color32::WHITE
                                            } else {
                                                palette.text_primary
                                            }
                                        } else {
                                            palette.text_secondary
                                        },
                                    ),
                                )
                                .fill(if active {
                                    palette.accent_a
                                } else {
                                    palette.card_fill
                                })
                                .corner_radius(egui::CornerRadius::same(6));
                                if ui.add(btn).clicked() {
                                    self.show_view(view);
                                }
                            }
                        });
                    });
            }
        }
    }

    fn scan_command(&self) -> Command {
        let settings = self.desk.scan_settings(&self.prefs);
        Command::ScanCapture {
            device_id: None,
            source: settings.source,
            output_dir: None,
            mode: settings.mode.to_string(),
            dpi: settings.dpi,
            duplex: settings.duplex,
        }
    }

    /// Scan for the current scan page.
    fn trigger_hardware_scan(&mut self) {
        if self.scanning {
            return;
        }
        if self.desk == ScanDesk::Photo && self.photo_kind == PhotoKind::Film {
            self.show_desk(ScanDesk::Photo);
            let hint = self.catalog.tr("ui.scan.film_hint").to_string();
            self.push_log("WARN", hint);
            return;
        }
        let desk = self.desk;
        let command = self.scan_command();
        self.scanning = true;
        self.busy_label = Some("Scanning...".to_string());
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine()
                .and_then(|mut eng| eng.dispatch(command).map_err(|e| e.to_string()));
            let _ = tx.send(BgResult::ScanDone { desk, res });
        });
    }

    fn trigger_photocopy(&mut self) {
        if self.scanning {
            return;
        }
        let settings = ScanDesk::Doc.scan_settings(&self.prefs);
        self.scanning = true;
        self.busy_label = Some("Photocopying...".to_string());
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.dispatch(Command::ScanPhotocopy {
                    device_id: None,
                    source: settings.source,
                    mode: settings.mode.to_string(),
                    dpi: settings.dpi,
                    duplex: settings.duplex,
                })
                .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::PhotocopyDone(res));
        });
    }

    fn render_page_rail(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("page_rail")
            .resizable(true)
            .default_size(240.0)
            .show(ui, |ui| {
                let pile = &mut self.piles[self.desk.index()];
                ui.heading(self.catalog.tr("ui.pages.header"));
                ui.horizontal(|ui| {
                    ui.small(self.catalog.tr("ui.pages.drag_hint"));
                    if pile.pages.iter().any(|p| p.selected)
                        && ui
                            .small_button(self.catalog.tr("ui.action.remove_selected"))
                            .clicked()
                    {
                        pile.remove_selected();
                    }
                });
                ui.separator();

                let mut reorder: Option<(usize, usize)> = None;
                egui::ScrollArea::vertical()
                    .id_salt(("page_rail_scroll", self.desk.index()))
                    .show(ui, |ui| {
                        for idx in 0..pile.pages.len() {
                            let is_active = idx == pile.active_idx;
                            let page = &mut pile.pages[idx];
                            let resp = ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    let name = format!("p.{} {}", idx + 1, page.label);
                                    let tick = ui.checkbox(&mut page.selected, "");
                                    tick.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::CheckBox,
                                            true,
                                            page.selected,
                                            &name,
                                        )
                                    });
                                    if let Some(tex) = &page.texture {
                                        ui.add(
                                            egui::Image::new(tex).max_size(egui::vec2(42.0, 56.0)),
                                        );
                                    }
                                    ui.selectable_label(is_active, name)
                                })
                                .inner
                            });
                            if resp.inner.clicked() {
                                pile.active_idx = idx;
                            }

                            let card_resp = resp.inner.interact(egui::Sense::click_and_drag());
                            if card_resp.drag_started() {
                                pile.drag_source_idx = Some(idx);
                            }
                            if card_resp.hovered() && ui.input(|i| i.pointer.any_released()) {
                                if let Some(src) = pile.drag_source_idx {
                                    if src != idx {
                                        reorder = Some((src, idx));
                                    }
                                }
                                pile.drag_source_idx = None;
                            }
                        }
                    });

                if let Some((from, to)) = reorder {
                    pile.move_page(from, to);
                }
            });
    }

    fn render_welcome(&mut self, ctx: &egui::Context) {
        if !self.show_welcome {
            return;
        }
        let palette = self.skin.palette();
        let ready = WelcomeReadiness {
            available_engines: self.cached_avail_engines,
            scanner_count: self.scanner_count,
            corpus_count: self.cached_corpus_count,
            probe_done: self.probe_done,
        };
        let mut startup_changed = false;
        let action = draw_welcome_screen(
            ctx,
            &palette,
            &self.catalog,
            &ready,
            &mut self.prefs.show_welcome_on_startup,
            &mut startup_changed,
        );
        if startup_changed {
            self.persist_prefs();
        }
        match action {
            WelcomeAction::None => {}
            WelcomeAction::ScanNow => {
                self.show_welcome = false;
                self.show_desk(ScanDesk::Doc);
                self.trigger_hardware_scan();
            }
            WelcomeAction::OpenFile => {
                self.show_welcome = false;
                self.show_desk(ScanDesk::Doc);
                self.pick_files(ctx);
            }
            WelcomeAction::OpenHelp => {
                self.show_welcome = false;
                self.help.open_tab(HelpTab::Quickstart);
            }
            WelcomeAction::EnterWorkspace => {
                self.show_welcome = false;
            }
        }
    }
}

impl eframe::App for OcrCraftApp {
    fn on_exit(&mut self) {
        self.finish_watch();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.resume_watch(&ctx);
        self.poll_background(&ctx);
        self.apply_theme(&ctx);
        Self::handle_zoom(&ctx);
        self.handle_shortcuts(&ctx);
        self.render_menu_bar(ui);
        self.render_nav(ui);
        if matches!(self.active_view, ActiveView::Scan(_)) {
            self.render_page_rail(ui);
        }
        if self.active_view == ActiveView::PdfStudio {
            self.render_pdf_rail(ui);
        }
        let palette = self.skin.palette();
        let doc_chars = self
            .pile()
            .active()
            .map_or(0, |p| p.ocr_text.chars().count());
        let has_active_page = self.pile().active().is_some();
        let dock_action = self.chat_dock.draw(
            ui,
            &palette,
            &self.catalog,
            &self.prefs.ollama_host,
            &mut self.prefs.ollama_model,
            &self.ollama_models,
            doc_chars,
            has_active_page,
        );
        match dock_action {
            ChatDockAction::None => {}
            ChatDockAction::SendPrompt(prompt) => self.spawn_chat_message(&ctx, prompt),
            ChatDockAction::StopStream => {
                self.push_log("INFO", "AI Chat stream cancelled");
            }
            ChatDockAction::RefreshModels => self.spawn_test_ollama(),
            ChatDockAction::ApplyToOcr(text) => {
                if let Some(page) = self.pile_mut().active_mut() {
                    page.ocr_text = text;
                    page.text_changed();
                    self.push_log("INFO", "Applied AI reply to active page OCR text");
                }
            }
            ChatDockAction::ExportSaved(path) => {
                self.push_log("INFO", format!("Exported AI Chat -> {path}"));
            }
            ChatDockAction::ExportError(err) => self.push_log("ERR", err),
            ChatDockAction::PrefsChanged => {
                self.prefs.chat_dock_open = self.chat_dock.open;
                self.prefs.chat_personality = self.chat_dock.personality.id().to_string();
                self.persist_prefs();
            }
        }
        self.render_welcome(&ctx);
        self.help.draw(&ctx, &palette, &self.catalog);

        // Support OS file drop straight into the page rail
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            let is_pdf = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            if is_pdf && self.active_view == ActiveView::PdfStudio {
                self.open_pdf(&ctx, path);
                continue;
            }
            self.show_desk(self.desk);
            self.add_page_from_path(&ctx, self.desk, path);
        }

        egui::Panel::bottom("status_bar")
            .frame(
                egui::Frame::new()
                    .fill(palette.chassis)
                    .stroke(egui::Stroke::new(0.8, palette.card_border))
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    status_led(
                        ui,
                        if self.busy_label.is_some() {
                            palette.accent_warn
                        } else {
                            palette.accent_ok
                        },
                    );
                    let status_txt = if let Some(b) = &self.busy_label {
                        b.as_str()
                    } else if self.last_status.is_empty() {
                        "Ready"
                    } else {
                        self.last_status.as_str()
                    };
                    ui.small(status_txt);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.small(
                            egui::RichText::new(format!(
                                "{}  |  {}  |  {}",
                                self.skin.skin.label(),
                                self.prefs.nav_layout.label(),
                                self.locale.short_code()
                            ))
                            .color(palette.text_secondary),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let t = if self.skin.animate_backdrop {
                    ctx.input(|i| i.time) as f32
                } else {
                    0.0
                };
                paint_backdrop(
                    ui,
                    &palette,
                    self.skin.backdrop,
                    t,
                    0.45,
                    self.skin.backdrop_intensity,
                );
                if self.skin.animate_backdrop && self.skin.backdrop.animated() {
                    ctx.request_repaint();
                }
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| match self.active_view {
                        ActiveView::Scan(_) => self.draw_scan_desk(ui, &palette),
                        ActiveView::PdfStudio => self.draw_pdf_studio(ui, &palette),
                        ActiveView::Compare => {
                            skin_card(ui, &palette, |ui| {
                                ui.columns(2, |cols| {
                                    cols[0].add(
                                        egui::TextEdit::multiline(&mut self.left_diff)
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(8),
                                    );
                                    cols[1].add(
                                        egui::TextEdit::multiline(&mut self.right_diff)
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(8),
                                    );
                                });
                                if ui.button(self.catalog.tr("ui.action.compare")).clicked() {
                                    if let Ok(CommandResult::Diff(rep)) =
                                        self.engine.dispatch(Command::DiffCompare {
                                            left_text: self.left_diff.clone(),
                                            right_text: self.right_diff.clone(),
                                            left_label: "Original".to_string(),
                                            right_label: "Revised".to_string(),
                                        })
                                    {
                                        let pct = format!("{:.2}", rep.similarity_percent);
                                        let hdr = self
                                            .catalog
                                            .tr("ui.compare.match_pct")
                                            .replace("{pct}", &pct);
                                        self.diff_output = format!("{hdr}\n\n{}", rep.unified_diff);
                                    }
                                }
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.diff_output)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(10),
                                );
                            });
                        }
                        ActiveView::Corpus => {
                            if !self.corpus_ui.loaded {
                                self.refresh_corpus();
                            }
                            let act = self.corpus_ui.draw(ui, &palette, &self.catalog);
                            match act {
                                CorpusAction::None => {}
                                CorpusAction::Refresh => self.refresh_corpus(),
                                CorpusAction::OpenInWorkspace(doc) => {
                                    let title = doc.title.clone();
                                    self.open_from_depot(&ctx, doc);
                                    self.show_desk(ScanDesk::Doc);
                                    self.push_log("INFO", format!("Opened '{title}' in Doc Scan"));
                                }
                                CorpusAction::SendToCompareLeft(doc) => {
                                    self.left_diff = doc.ocr_text;
                                    self.active_view = ActiveView::Compare;
                                    self.push_log(
                                        "INFO",
                                        format!("Loaded '{}' into Compare (Left)", doc.title),
                                    );
                                }
                                CorpusAction::SendToCompareRight(doc) => {
                                    self.right_diff = doc.ocr_text;
                                    self.active_view = ActiveView::Compare;
                                    self.push_log(
                                        "INFO",
                                        format!("Loaded '{}' into Compare (Right)", doc.title),
                                    );
                                }
                                CorpusAction::AskAi(doc) => {
                                    let title = doc.title.clone();
                                    self.open_from_depot(&ctx, doc);
                                    self.chat_dock.open = true;
                                    self.prefs.chat_dock_open = true;
                                    self.persist_prefs();
                                    self.push_log(
                                        "INFO",
                                        format!("Attached '{}' to AI Chat Dock", title),
                                    );
                                }
                                CorpusAction::ExportDocx(doc) => {
                                    if let Some(chosen) = rfd::FileDialog::new()
                                        .add_filter("Word Document", &["docx"])
                                        .set_file_name(format!("{}.docx", doc.title))
                                        .save_file()
                                    {
                                        match self.engine.dispatch(Command::ExportDocx {
                                            text: doc.ocr_text,
                                            output_path: chosen.to_string_lossy().into_owned(),
                                            title: Some(doc.title),
                                            overwrite: true,
                                        }) {
                                            Ok(CommandResult::Export(rep)) => {
                                                self.push_log(
                                                    "INFO",
                                                    format!("Exported DOCX -> {}", rep.output_path),
                                                );
                                            }
                                            Err(err) => self.push_log("ERR", err.to_string()),
                                            Ok(_) => {}
                                        }
                                    }
                                }
                                CorpusAction::ExportRtf(doc) => {
                                    if let Some(chosen) = rfd::FileDialog::new()
                                        .add_filter("Rich Text", &["rtf"])
                                        .set_file_name(format!("{}.rtf", doc.title))
                                        .save_file()
                                    {
                                        match self.engine.dispatch(Command::ExportRtf {
                                            text: doc.ocr_text,
                                            output_path: chosen.to_string_lossy().into_owned(),
                                            title: Some(doc.title),
                                            overwrite: true,
                                        }) {
                                            Ok(CommandResult::Export(rep)) => {
                                                self.push_log(
                                                    "INFO",
                                                    format!("Exported RTF -> {}", rep.output_path),
                                                );
                                            }
                                            Err(err) => self.push_log("ERR", err.to_string()),
                                            Ok(_) => {}
                                        }
                                    }
                                }
                                CorpusAction::ExportMd(doc) => {
                                    if let Some(chosen) = rfd::FileDialog::new()
                                        .add_filter("Markdown", &["md"])
                                        .set_file_name(format!("{}.md", doc.title))
                                        .save_file()
                                    {
                                        let body = format!("# {}\n\n{}\n", doc.title, doc.ocr_text);
                                        match std::fs::write(&chosen, body) {
                                            Ok(()) => self.push_log(
                                                "INFO",
                                                format!("Exported MD -> {}", chosen.display()),
                                            ),
                                            Err(e) => self
                                                .push_log("ERR", format!("MD write failed: {e}")),
                                        }
                                    }
                                }
                                CorpusAction::PublishWikiCraft(doc) => {
                                    match self.engine.dispatch(Command::WikiCraftPublish {
                                        title: doc.title,
                                        ocr_text: doc.ocr_text,
                                        slug: None,
                                        source_path: if doc.source_path.is_empty() {
                                            None
                                        } else {
                                            Some(doc.source_path)
                                        },
                                        tags: doc.tags,
                                    }) {
                                        Ok(CommandResult::WikiPublish(rep)) => {
                                            self.push_log(
                                                "INFO",
                                                format!(
                                                    "WikiCraft ({}) -> {}",
                                                    rep.delivered_via, rep.slug
                                                ),
                                            );
                                        }
                                        Err(err) => self.push_log("ERR", err.to_string()),
                                        Ok(_) => {}
                                    }
                                }
                                CorpusAction::DeleteDoc(id) => {
                                    match self.engine.delete_corpus_doc(&id) {
                                        Ok(true) => {
                                            self.refresh_corpus();
                                            self.push_log(
                                                "INFO",
                                                format!("Deleted corpus document {id}"),
                                            );
                                        }
                                        Ok(false) => self
                                            .push_log("WARN", format!("Document not found: {id}")),
                                        Err(err) => self.push_log("ERR", err.to_string()),
                                    }
                                }
                            }
                        }
                        ActiveView::Chat => {
                            if !self.chat_dock.open {
                                self.chat_dock.open = true;
                                self.prefs.chat_dock_open = true;
                                self.persist_prefs();
                            }
                            let dock_title = self.catalog.tr("ui.chat.dock_open_title").to_string();
                            let dock_hint = self.catalog.tr("ui.chat.dock_open_hint").to_string();
                            let ret_ws = self.catalog.tr("ui.chat.return_workspace").to_string();
                            skin_card(ui, &palette, |ui| {
                                ui.heading(&dock_title);
                                ui.add_space(6.0);
                                ui.label(&dock_hint);
                                ui.add_space(8.0);
                                if ui.button(&ret_ws).clicked() {
                                    self.show_desk(self.desk);
                                }
                            });
                        }
                        ActiveView::Log => {
                            let clear_lbl = self.catalog.tr("ui.log.clear").to_string();
                            let open_lbl = self.catalog.tr("ui.log.open_scans").to_string();
                            skin_card(ui, &palette, |ui| {
                                ui.horizontal(|ui| {
                                    if ui.button(&open_lbl).clicked() {
                                        if let Ok(base) = std::env::var("LOCALAPPDATA") {
                                            let dir =
                                                PathBuf::from(base).join("ocrcraft").join("scans");
                                            let _ = std::fs::create_dir_all(&dir);
                                            open_in_explorer(&dir);
                                        }
                                    }
                                    if ui.button(&clear_lbl).clicked() {
                                        self.logs.clear();
                                    }
                                });
                                ui.separator();
                                egui::ScrollArea::vertical()
                                    .id_salt("log_scroll")
                                    .show(ui, |ui| {
                                        for entry in self.logs.iter().rev() {
                                            let col = match entry.level {
                                                "ERR" => error_color(&palette),
                                                "WARN" => palette.accent_warn,
                                                _ => palette.text_primary,
                                            };
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "[{}] [{}] {}",
                                                    entry.time, entry.level, entry.message
                                                ))
                                                .monospace()
                                                .color(col),
                                            );
                                        }
                                    });
                            });
                        }
                        ActiveView::Settings => {
                            let title_lbl = self.catalog.tr("ui.settings.title").to_string();
                            let theme_lbl = self.catalog.tr("ui.settings.theme").to_string();
                            let lang_lbl = self.catalog.tr("ui.settings.language").to_string();
                            let eng_lbl = self.catalog.tr("ui.settings.default_engine").to_string();
                            let src_lbl = self.catalog.tr("ui.settings.scan_source").to_string();
                            let duplex_lbl = self.catalog.tr("ui.settings.duplex").to_string();
                            let split_lbl =
                                self.catalog.tr("ui.settings.auto_split_spread").to_string();
                            let rtl_lbl = self.catalog.tr("ui.settings.book_rtl").to_string();
                            let auto_ocr_lbl = self.catalog.tr("ui.settings.auto_ocr").to_string();
                            let welcome_lbl =
                                self.catalog.tr("ui.welcome.show_on_startup").to_string();
                            let llm_hdr = self.catalog.tr("ui.settings.llm_header").to_string();
                            let host_lbl = self.catalog.tr("ui.settings.ollama_host").to_string();
                            let model_lbl = self.catalog.tr("ui.settings.ollama_model").to_string();
                            let test_lbl = self.catalog.tr("ui.settings.test_ollama").to_string();
                            let escl_lbl = self.catalog.tr("ui.settings.escl_url").to_string();
                            let save_lbl = self.catalog.tr("ui.settings.save").to_string();

                            ui.heading(&title_lbl);
                            ui.separator();

                            let nav_layout_lbl =
                                self.catalog.tr("ui.settings.nav_layout").to_string();
                            let sidebar_lbl = self.catalog.tr("ui.nav.sidebar").to_string();
                            let topbar_lbl = self.catalog.tr("ui.nav.topbar").to_string();
                            let _ = &theme_lbl;
                            egui::ScrollArea::vertical()
                                .id_salt("settings_scroll")
                                .show(ui, |ui| {
                                    skin_settings_card(ui, &mut self.skin);
                                    ui.add_space(8.0);
                                    skin_card(ui, &palette, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(&nav_layout_lbl);
                                            if ui
                                                .selectable_value(
                                                    &mut self.prefs.nav_layout,
                                                    NavLayout::Sidebar,
                                                    &sidebar_lbl,
                                                )
                                                .changed()
                                            {
                                                self.persist_prefs();
                                            }
                                            if ui
                                                .selectable_value(
                                                    &mut self.prefs.nav_layout,
                                                    NavLayout::Topbar,
                                                    &topbar_lbl,
                                                )
                                                .changed()
                                            {
                                                self.persist_prefs();
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(&lang_lbl);
                                            if locale_selector(
                                                ui,
                                                "ocrcraft_settings_locale",
                                                &mut self.locale_state.locale,
                                            ) {
                                                let picked = Locale::from_code(
                                                    self.locale_state.locale.code(),
                                                );
                                                self.set_locale(picked);
                                            }
                                        });
                                    });
                                    ui.add_space(8.0);

                                    skin_card(ui, &palette, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(&eng_lbl);
                                            let list =
                                                egui::ComboBox::from_id_salt("settings_engine")
                                                    .selected_text(&self.prefs.default_engine)
                                                    .show_ui(ui, |ui| {
                                                        for eng in scan_ui::ENGINES {
                                                            if ui
                                                                .selectable_value(
                                                                    &mut self.prefs.default_engine,
                                                                    eng.to_string(),
                                                                    eng,
                                                                )
                                                                .changed()
                                                            {
                                                                self.selected_engine =
                                                                    eng.to_string();
                                                                self.persist_prefs();
                                                            }
                                                        }
                                                    });
                                            name_control(&list.response, &eng_lbl);
                                            self.draw_language_choice(ui, "settings_language");
                                        });

                                        if ui
                                            .checkbox(
                                                &mut self.prefs.auto_ocr_after_scan,
                                                &auto_ocr_lbl,
                                            )
                                            .changed()
                                        {
                                            self.persist_prefs();
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label(&src_lbl);
                                            let list = egui::ComboBox::from_id_salt(
                                                "settings_scan_source",
                                            )
                                            .selected_text(&self.prefs.default_scan_source)
                                            .show_ui(ui, |ui| {
                                                for src in ["default", "flatbed", "feeder", "auto"]
                                                {
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.prefs.default_scan_source,
                                                            src.to_string(),
                                                            src,
                                                        )
                                                        .changed()
                                                    {
                                                        self.persist_prefs();
                                                    }
                                                }
                                            });
                                            name_control(&list.response, &src_lbl);
                                        });
                                        if ui
                                            .checkbox(&mut self.prefs.duplex, &duplex_lbl)
                                            .changed()
                                        {
                                            self.persist_prefs();
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.prefs.auto_split_book_spread,
                                                &split_lbl,
                                            )
                                            .changed()
                                        {
                                            self.persist_prefs();
                                        }
                                        if ui
                                            .checkbox(&mut self.prefs.book_rtl_order, &rtl_lbl)
                                            .changed()
                                        {
                                            self.persist_prefs();
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.prefs.show_welcome_on_startup,
                                                &welcome_lbl,
                                            )
                                            .changed()
                                        {
                                            self.persist_prefs();
                                        }

                                        ui.separator();
                                        ui.strong(&llm_hdr);
                                        ui.horizontal(|ui| {
                                            ui.label(&host_lbl);
                                            let field = ui
                                                .text_edit_singleline(&mut self.prefs.ollama_host);
                                            name_control(&field, &host_lbl);
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(&model_lbl);
                                            let field = ui
                                                .text_edit_singleline(&mut self.prefs.ollama_model);
                                            name_control(&field, &model_lbl);
                                            if ui.button(&test_lbl).clicked() {
                                                self.spawn_test_ollama();
                                            }
                                        });
                                        if !self.ollama_models.is_empty() {
                                            let models = self.ollama_models.clone();
                                            ui.horizontal_wrapped(|ui| {
                                                for m in models {
                                                    if ui.small_button(&m).clicked() {
                                                        self.prefs.ollama_model = m;
                                                        self.persist_prefs();
                                                    }
                                                }
                                            });
                                        }

                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.label(&escl_lbl);
                                            let field = ui.text_edit_singleline(
                                                &mut self.prefs.escl_scanner_url,
                                            );
                                            name_control(&field, &escl_lbl);
                                        });

                                        ui.add_space(6.0);
                                        if ui.button(&save_lbl).clicked() {
                                            self.persist_prefs();
                                            self.push_log("INFO", "Settings saved");
                                        }
                                    });
                                });
                        }
                    });
            });
    }
}

/// Resolve Windows Explorer by its full system path.
pub(crate) fn explorer_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("explorer.exe")
}

/// Open a folder or selection in Windows Explorer using its full system path.
pub(crate) fn open_in_explorer(arg: impl AsRef<std::ffi::OsStr>) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new(explorer_exe())
            .arg(arg.as_ref())
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    let _ = arg;
}

fn main() -> eframe::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png"));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon.unwrap_or_default())
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OCRCraft",
        options,
        Box::new(|cc| {
            craft_biz_ui::theme::install_fonts(&cc.egui_ctx);
            OcrCraftApp::new()
                .map(|app| Box::new(app) as Box<dyn eframe::App>)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
        }),
    )
}

#[cfg(test)]
mod tests {

    use super::*;

    fn app(prefs: AppPrefs) -> Result<OcrCraftApp, ocrcraft_core::CoreError> {
        Ok(OcrCraftApp::with_state(
            OcrCraftEngine::new()?,
            AppPrefs {
                auto_ocr_after_scan: false,
                ..prefs
            },
        ))
    }

    /// Pretend the scanner delivered one double page for `desk`; returns the pages per desk.
    fn scan_one_spread(app: &mut OcrCraftApp, desk: ScanDesk, name: &str) -> [usize; 3] {
        let dir = std::env::temp_dir().join(format!("ocrcraft_desk_{}_{name}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let file = dir.join("scan.png");
        let img = image::RgbImage::from_fn(400, 200, |x, _| {
            image::Rgb([if (195..205).contains(&x) { 40 } else { 240 }; 3])
        });
        assert!(img.save(&file).is_ok());
        let res = Ok(CommandResult::ScanCapture(
            ocrcraft_core::scanner::ScanCaptureReport {
                device_id: "test".to_string(),
                source: "flatbed".to_string(),
                mode: "document".to_string(),
                duplex: false,
                duplex_supported: None,
                requested_dpi: None,
                actual_dpi: None,
                output_dir: dir.to_string_lossy().into_owned(),
                files: vec![file.to_string_lossy().into_owned()],
                warnings: Vec::new(),
            },
        ));
        app.scanning = true;
        assert!(app.bg_tx.send(BgResult::ScanDone { desk, res }).is_ok());
        app.poll_background(&egui::Context::default());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!app.scanning);
        [0, 1, 2].map(|i| app.piles[i].pages.len())
    }

    #[test]
    fn the_book_split_setting_leaves_documents_and_photos_whole(
    ) -> Result<(), ocrcraft_core::CoreError> {
        let mut app = app(AppPrefs {
            auto_split_book_spread: true,
            ..AppPrefs::default()
        })?;
        assert_eq!(scan_one_spread(&mut app, ScanDesk::Doc, "doc"), [1, 0, 0]);
        assert_eq!(scan_one_spread(&mut app, ScanDesk::Photo, "pho"), [1, 0, 1]);
        assert_eq!(scan_one_spread(&mut app, ScanDesk::Book, "book"), [1, 2, 1]);
        assert_eq!(app.active_view, ActiveView::Scan(ScanDesk::Book));
        Ok(())
    }

    #[test]
    fn the_icon_is_a_picture() {
        let icon = include_bytes!("../../../assets/icon.png");
        assert!(eframe::icon_data::from_png_bytes(icon).is_ok());
    }

    #[test]
    fn every_page_of_a_tiff_becomes_a_page() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = app(AppPrefs::default())?;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("ocrcraft_ui_tif_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("fax.tif");
        let mut out = tiff::encoder::TiffEncoder::new(std::fs::File::create(&file)?)?;
        for shade in [0_u8, 120, 255] {
            out.write_image::<tiff::encoder::colortype::Gray8>(30, 20, &[shade; 600])?;
        }
        drop(out);
        app.add_page_from_path(&ctx, ScanDesk::Doc, file);
        for _ in 0..400 {
            app.poll_background(&ctx);
            if !app.pile().pages.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let labels: Vec<&str> = app.pile().pages.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["fax.tif p.1", "fax.tif p.2", "fax.tif p.3"]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_page_read_on_its_side_is_shown_upright() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = app(AppPrefs::default())?;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("ocrcraft_ui_turn_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("side.png");
        image::RgbImage::new(100, 40).save(&file)?;
        app.add_page_from_path(&ctx, ScanDesk::Doc, file.clone());
        let mut done = CommandResult::Ocr {
            engine: "winrt".to_string(),
            source_path: file.to_string_lossy().into_owned(),
            text: "Dear".to_string(),
            words: vec![ocrcraft_core::ocr_winrt::OcrWordBox {
                text: "Dear".to_string(),
                bbox: [0.0, 0.0, 10.0, 20.0],
            }],
            language: "en".to_string(),
            confidence: None,
            deterministic_demo: false,
            page_count: 1,
            rotation: 90,
            readable: true,
            warnings: vec!["was turned".to_string()],
        };
        let page_id = app.pile().pages[0].id;
        let upright = upright_copy(&mut done, &dir.join("pages"), page_id)?;
        app.bg_tx.send(BgResult::OcrDone {
            page_id,
            upright,
            res: Ok(done),
        })?;
        app.poll_background(&ctx);
        let page = &app.pile().pages[0];
        let shown = page.file_path.clone().unwrap_or_default();
        assert_ne!(shown, file);
        assert_eq!(image::image_dimensions(&shown)?, (40, 100));
        // Turned clockwise, the left upper corner becomes the right upper one.
        assert_eq!(page.checked.words()[0].bbox, [20.0, 0.0, 40.0, 10.0]);
        assert_eq!(page.notes, ["was turned"]);
        assert_eq!(image::image_dimensions(&file)?, (100, 40));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_repaired_photo_is_compared_with_the_picture_as_opened(
    ) -> Result<(), ocrcraft_core::CoreError> {
        let mut app = app(AppPrefs::default())?;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("ocrcraft_compare_{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let file = dir.join("slide.png");
        let img = image::RgbImage::from_fn(40, 30, |x, _| image::Rgb([100 + x as u8; 3]));
        assert!(img.save(&file).is_ok());
        app.show_desk(ScanDesk::Photo);
        app.add_page_from_path(&ctx, ScanDesk::Photo, file);
        let opened = app.pile().active().and_then(|p| p.texture.clone());
        assert!(opened.is_some());

        // Two repairs in a row still compare with the first picture.
        for _ in 0..2 {
            let Some(page) = app.pile().active() else {
                break;
            };
            let page_id = page.id;
            let command = photo_repair::restore_fading(page.path_or_label());
            let res = app.engine.dispatch(command).map_err(|e| e.to_string());
            app.photo_done(&ctx, page_id, res);
        }
        assert_eq!(app.pile().pages.len(), 3);
        let before = app.pile().active().and_then(|p| p.before.clone());
        assert_eq!(before.map(|t| t.id()), opened.map(|t| t.id()));

        // Turned, the two pictures would no longer lie on top of each other.
        app.edit_active_image(&ctx, |path| Command::ImageRotate { path, degrees: 90 });
        assert!(app.pile().active().is_some_and(|p| p.before.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn folder_repair_reports_back_to_the_page() -> Result<(), ocrcraft_core::CoreError> {
        let mut app = app(AppPrefs::default())?;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("ocrcraft_folder_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        for name in ["a.png", "b.png"] {
            let img = image::RgbImage::from_fn(40, 30, |x, _| image::Rgb([100 + x as u8; 3]));
            assert!(img.save(dir.join(name)).is_ok());
        }
        app.show_desk(ScanDesk::Photo);
        // Chosen under Slides & Negatives, so it must not count under Prints.
        app.photo.steps.negative = Some(photo_repair::Negative::Colour);
        app.start_folder_repair(dir.clone());
        assert!(app.photo.folder_progress.is_some());
        // Up to a minute: a busy PC or a CI runner can be slow.
        for _ in 0..1200 {
            app.poll_background(&ctx);
            if app.photo.folder_progress.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(app.photo.last_output, Some(dir.join("repaired-fading")));
        assert!(
            app.last_status.contains("2 repaired"),
            "{}",
            app.last_status
        );
        assert!(dir.join("repaired-fading").join("b.png").is_file());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn right_to_left_books_get_the_right_half_first() -> Result<(), ocrcraft_core::CoreError> {
        let mut first_labels = Vec::new();
        for rtl in [false, true] {
            let mut app = app(AppPrefs {
                auto_split_book_spread: true,
                book_rtl_order: rtl,
                ..AppPrefs::default()
            })?;
            scan_one_spread(&mut app, ScanDesk::Book, if rtl { "rtl" } else { "ltr" });
            first_labels.push(app.piles[1].pages[0].label.clone());
        }
        assert!(first_labels[0].contains("left"), "{first_labels:?}");
        assert!(first_labels[1].contains("right"), "{first_labels:?}");
        Ok(())
    }

    #[test]
    fn a_book_scan_ignores_what_was_scanned_before() -> Result<(), ocrcraft_core::CoreError> {
        let mut app = app(AppPrefs::default())?;
        app.show_desk(ScanDesk::Photo);
        app.photo_kind = PhotoKind::Film;
        // Film cannot be lit through Windows, so no scan may start.
        app.trigger_hardware_scan();
        assert!(!app.scanning);

        app.show_desk(ScanDesk::Book);
        let Command::ScanCapture { mode, dpi, .. } = app.scan_command() else {
            return Err(ocrcraft_core::CoreError::InvalidParameter(
                "not a scan command".to_string(),
            ));
        };
        assert_eq!((mode.as_str(), dpi), ("document", Some(300)));
        Ok(())
    }

    #[test]
    fn glyph_allowlist_forbids_tofu_symbols() {
        let src = concat!(
            include_str!("check_ui.rs"),
            include_str!("main.rs"),
            include_str!("pdf_ui.rs"),
            include_str!("photo_repair.rs"),
            include_str!("photo_ui.rs"),
            include_str!("scan_desk.rs"),
            include_str!("scan_ui.rs"),
            include_str!("table_layout.rs"),
            include_str!("watch_ui.rs")
        );
        for ch in src.chars() {
            assert!(
                ch.is_ascii() || matches!(ch, '\u{00B0}' | '\u{00D7}' | '\u{00B7}' | '\u{2026}'),
                "disallowed non-ASCII glyph in egui source: U+{:04X}",
                ch as u32
            );
        }
    }
}
