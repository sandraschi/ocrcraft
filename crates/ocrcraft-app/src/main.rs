#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

mod chat_dock;
mod corpus_ui;
mod help;
mod i18n;
mod llm_chat;
mod prefs;
mod theme;
mod welcome;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use ocrcraft_core::export::EpubChapter;
use ocrcraft_core::{Command, CommandResult, OcrCraftEngine};

use crate::chat_dock::{ChatDockAction, ChatDockState};
use crate::corpus_ui::{CorpusAction, CorpusUiState};
use crate::help::{HelpState, HelpTab};
use crate::i18n::{Catalog, Locale};
use crate::llm_chat::{list_ollama_models, stream_ollama_chat, ChatMessage};
use crate::prefs::{default_prefs_path, load_prefs, save_prefs, AppPrefs};
use crate::theme::{
    error_color, paint_backdrop, skin_card, skin_settings_card, status_led, theme_toggle_button,
    BackdropStyle, NavLayout, SkinId, SkinState,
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
        scanner_count: usize,
        corpus_count: usize,
    },
    OcrDone {
        page_id: u64,
        res: Result<CommandResult, String>,
    },
    ScanDone(Result<CommandResult, String>),
    PhotocopyDone(Result<CommandResult, String>),
    BatchDone(Result<CommandResult, String>),
    PdfRasterized {
        stem: String,
        res: Result<Vec<PathBuf>, String>,
    },
    MultiPdfDone(Result<CommandResult, String>),
    OllamaModels(Result<Vec<String>, String>),
    ChatChunk(String),
    ChatDone(Result<(), String>),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Workspace,
    BookScan,
    Compare,
    Corpus,
    Chat,
    Log,
    Settings,
}

struct PageCard {
    id: u64,
    label: String,
    file_path: Option<PathBuf>,
    selected: bool,
    ocr_text: String,
    /// Engine that produced `ocr_text`, if known ("auto" is a setting, not an engine).
    ocr_engine: Option<String>,
    texture: Option<egui::TextureHandle>,
}

struct OcrCraftApp {
    engine: OcrCraftEngine,
    prefs: AppPrefs,
    locale: Locale,
    catalog: Catalog,
    show_welcome: bool,
    active_view: ActiveView,
    selected_engine: String,
    selected_scan_mode: String,
    file_path_input: String,
    corpus_ui: CorpusUiState,
    pages: Vec<PageCard>,
    active_page_idx: usize,
    drag_source_idx: Option<usize>,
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
        let locale = Locale::from_code(&prefs.locale);
        let show_welcome = prefs.show_welcome_on_startup;
        let selected_engine = prefs.default_engine.clone();
        let selected_scan_mode = prefs.default_scan_mode.clone();
        let chat_dock = ChatDockState::new(prefs.chat_dock_open, &prefs.chat_personality);
        let (bg_tx, bg_rx) = mpsc::channel();

        // A2: probe engines, scanners, and corpus count ONCE in background (zero per-frame stalls)
        let probe_tx = bg_tx.clone();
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
                    scanner_count,
                    corpus_count,
                });
            }
        });

        let mut app = Self {
            engine,
            prefs,
            locale,
            catalog: Catalog::load(locale),
            show_welcome,
            active_view: ActiveView::Workspace,
            selected_engine,
            selected_scan_mode,
            file_path_input: String::new(),
            corpus_ui: CorpusUiState::default(),
            pages: Vec::new(),
            active_page_idx: 0,
            drag_source_idx: None,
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
        Ok(app)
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
        self.catalog = Catalog::load(locale);
        self.prefs.locale = locale.code().to_string();
        self.persist_prefs();
    }

    fn spawn_chat_message(&mut self, ctx: &egui::Context, prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() || self.chat_dock.streaming {
            return;
        }
        let doc_context = if self.active_page_idx < self.pages.len() {
            self.pages[self.active_page_idx].ocr_text.clone()
        } else {
            String::new()
        };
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
                    scanner_count,
                    corpus_count,
                } => {
                    self.cached_avail_engines = avail_engines;
                    self.scanner_count = scanner_count;
                    self.cached_corpus_count = corpus_count;
                    self.probe_done = true;
                }
                BgResult::OcrDone { page_id, res } => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Ocr {
                            text,
                            engine,
                            words,
                            ..
                        }) => {
                            if let Some(p) = self.pages.iter_mut().find(|p| p.id == page_id) {
                                p.ocr_text = text;
                                p.ocr_engine = Some(engine.clone());
                            }
                            self.last_status =
                                format!("OCR complete via {engine} ({} words)", words.len());
                        }
                        Err(err) => self.last_status = err,
                        Ok(_) => {}
                    }
                }
                BgResult::ScanDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::ScanCapture(rep)) => {
                            let auto_split = self.prefs.auto_split_book_spread
                                || self.active_view == ActiveView::BookScan
                                    && self.prefs.auto_split_book_spread;
                            let rtl = self.prefs.book_rtl_order;
                            let mut added_count = 0usize;
                            for f in &rep.files {
                                if auto_split {
                                    match self.engine.dispatch(Command::ImageSplitSpread {
                                        path: f.clone(),
                                        gutter_search_ratio: 0.2,
                                        trim_margin_px: 4,
                                    }) {
                                        Ok(CommandResult::SplitSpread(sp)) => {
                                            if rtl {
                                                self.add_page_from_path(
                                                    ctx,
                                                    PathBuf::from(&sp.right_path),
                                                );
                                                self.add_page_from_path(
                                                    ctx,
                                                    PathBuf::from(&sp.left_path),
                                                );
                                            } else {
                                                self.add_page_from_path(
                                                    ctx,
                                                    PathBuf::from(&sp.left_path),
                                                );
                                                self.add_page_from_path(
                                                    ctx,
                                                    PathBuf::from(&sp.right_path),
                                                );
                                            }
                                            added_count += 2;
                                            continue;
                                        }
                                        Err(err) => {
                                            self.push_log(
                                                "WARN",
                                                format!("Auto-split failed for {f}: {err}"),
                                            );
                                        }
                                        Ok(_) => {}
                                    }
                                }
                                self.add_page_from_path(ctx, PathBuf::from(f));
                                added_count += 1;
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
                                if !matches!(
                                    self.active_view,
                                    ActiveView::Workspace | ActiveView::BookScan
                                ) {
                                    self.active_view = ActiveView::Workspace;
                                }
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
                                if self.prefs.auto_ocr_after_scan {
                                    self.spawn_ocr_active_page();
                                }
                            }
                        }
                        Err(err) => self.push_log("ERR", format!("Scan failed: {err}")),
                        Ok(_) => {}
                    }
                }
                BgResult::PhotocopyDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Photocopy(rep)) => {
                            for f in &rep.files {
                                self.add_page_from_path(ctx, PathBuf::from(f));
                            }
                            if !rep.files.is_empty() {
                                self.show_welcome = false;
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
                BgResult::BatchDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Batch(rep)) => {
                            self.corpus_changed();
                            self.last_status = format!(
                                "Hot Folder: {} processed, {} failed, {} skipped -> {}",
                                rep.processed_count,
                                rep.failed_count,
                                rep.skipped_count,
                                rep.output_dir
                            );
                        }
                        Err(err) => self.last_status = err,
                        Ok(_) => {}
                    }
                }
                BgResult::PdfRasterized { stem, res } => {
                    self.busy_label = None;
                    match res {
                        Ok(rendered_pages) => {
                            let count = rendered_pages.len();
                            for (idx, png_path) in rendered_pages.into_iter().enumerate() {
                                let id = self.next_page_id;
                                self.next_page_id = self.next_page_id.saturating_add(1);
                                let texture = Self::load_texture(ctx, &png_path, id);
                                self.pages.push(PageCard {
                                    id,
                                    label: format!("{stem} p.{}", idx + 1),
                                    file_path: Some(png_path),
                                    selected: false,
                                    ocr_text: String::new(),
                                    ocr_engine: None,
                                    texture,
                                });
                            }
                            self.active_page_idx = self.pages.len().saturating_sub(1);
                            self.last_status =
                                format!("Rasterized {count} PDF page(s) from {stem}.pdf");
                        }
                        Err(err) => self.last_status = format!("PDF load failed: {err}"),
                    }
                }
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
        if self.busy_label.is_some() || self.chat_dock.streaming {
            ctx.request_repaint();
        }
    }

    fn selected_or_all_page_paths(&self) -> Vec<String> {
        let selected: Vec<String> = self
            .pages
            .iter()
            .filter(|p| p.selected)
            .filter_map(|p| p.file_path.as_ref())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if !selected.is_empty() {
            return selected;
        }
        self.pages
            .iter()
            .filter_map(|p| p.file_path.as_ref())
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }

    fn spawn_ocr_active_page(&mut self) {
        if self.active_page_idx >= self.pages.len() {
            return;
        }
        let page_id = self.pages[self.active_page_idx].id;
        let page_path = self.pages[self.active_page_idx]
            .file_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.pages[self.active_page_idx].label.clone());
        let engine_name = self.selected_engine.clone();
        self.busy_label = Some(format!("Running OCR ({engine_name})..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.dispatch(Command::OcrProcess {
                    path: page_path,
                    engine: engine_name,
                })
                .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::OcrDone { page_id, res });
        });
    }

    fn spawn_multi_searchable_pdf(&mut self) {
        let paths = self.selected_or_all_page_paths();
        if paths.is_empty() {
            self.last_status = "No file-backed pages to export".to_string();
            return;
        }
        let default_name = format!("{}_combined_searchable.pdf", paths[0]);
        let Some(chosen) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_file_name(
                std::path::Path::new(&default_name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("combined_searchable.pdf"),
            )
            .save_file()
        else {
            return;
        };
        let out = chosen.to_string_lossy().into_owned();
        let engine_name = self.selected_engine.clone();
        let count = paths.len();
        self.busy_label = Some(format!("Building {count}-page searchable PDF..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.dispatch(Command::PdfCreateSearchableBatch {
                    image_paths: paths,
                    output_path: out,
                    engine: engine_name,
                    overwrite: true,
                })
                .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::MultiPdfDone(res));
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

    fn add_page_from_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let is_pdf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        if is_pdf {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("document")
                .to_string();
            let out_dir = std::env::temp_dir().join(format!(
                "ocrcraft_ui_pdf_{}_{}",
                std::process::id(),
                self.next_page_id
            ));
            self.next_page_id = self.next_page_id.saturating_add(1);
            self.busy_label = Some(format!("Rasterizing {stem}.pdf..."));
            let tx = self.bg_tx.clone();
            let path_s = path.to_string_lossy().into_owned();
            std::thread::spawn(move || {
                let res = ocrcraft_core::pdf::rasterize_pdf_pages(&path_s, 150.0, &out_dir)
                    .map_err(|e| e.to_string());
                let _ = tx.send(BgResult::PdfRasterized { stem, res });
            });
            return;
        }

        let id = self.next_page_id;
        self.next_page_id = self.next_page_id.saturating_add(1);
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("page.png")
            .to_string();
        let texture = Self::load_texture(ctx, &path, id);
        self.pages.push(PageCard {
            id,
            label,
            file_path: Some(path),
            selected: false,
            ocr_text: String::new(),
            ocr_engine: None,
            texture,
        });
        self.active_page_idx = self.pages.len().saturating_sub(1);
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
            if let Some(p) = rfd::FileDialog::new()
                .add_filter(
                    "Documents & Images",
                    &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "pdf"],
                )
                .pick_file()
            {
                self.add_page_from_path(ctx, p);
                self.show_welcome = false;
                self.active_view = ActiveView::Workspace;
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
                    let browse_lbl = self.catalog.tr("ui.action.browse_file").to_string();
                    let welcome_lbl = self.catalog.tr("menu.file.welcome").to_string();
                    let quit_lbl = self.catalog.tr("menu.file.quit").to_string();
                    ui.menu_button(menu_file, |ui| {
                        if ui.button(&browse_lbl).clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter(
                                    "Documents & Images",
                                    &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "pdf"],
                                )
                                .pick_file()
                            {
                                self.add_page_from_path(&ctx, p);
                                self.show_welcome = false;
                                self.active_view = ActiveView::Workspace;
                            }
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
                    ui.menu_button(self.catalog.tr("menu.edit"), |ui| {
                        if ui.button(self.catalog.tr("ui.action.clear_text")).clicked() {
                            if self.active_page_idx < self.pages.len() {
                                self.pages[self.active_page_idx].ocr_text.clear();
                            }
                            ui.close();
                        }
                        if ui
                            .button(self.catalog.tr("ui.action.remove_selected"))
                            .clicked()
                        {
                            self.pages.retain(|p| !p.selected);
                            if self.active_page_idx >= self.pages.len() {
                                self.active_page_idx = self.pages.len().saturating_sub(1);
                            }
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
                            self.spawn_multi_searchable_pdf();
                            ui.close();
                        }
                    });
                    ui.menu_button(self.catalog.tr("menu.window"), |ui| {
                        for (view, key) in [
                            (ActiveView::Workspace, "ui.nav.workspace"),
                            (ActiveView::BookScan, "ui.nav.book_scan"),
                            (ActiveView::Compare, "ui.nav.compare"),
                            (ActiveView::Corpus, "ui.nav.corpus"),
                            (ActiveView::Chat, "ui.nav.chat"),
                            (ActiveView::Log, "ui.nav.log"),
                            (ActiveView::Settings, "ui.nav.settings"),
                        ] {
                            if ui.button(self.catalog.tr(key)).clicked() {
                                self.active_view = view;
                                ui.close();
                            }
                        }
                    });
                    let help_center_lbl = self.catalog.tr("menu.help.center").to_string();
                    let help_keys_lbl = self.catalog.tr("menu.help.shortcuts").to_string();
                    let help_cmds_lbl = self.catalog.tr("menu.help.commands").to_string();
                    let help_welcome_lbl = self.catalog.tr("menu.file.welcome").to_string();
                    let help_about_lbl = self.catalog.tr("menu.help.about").to_string();
                    ui.menu_button(self.catalog.tr("menu.help"), |ui| {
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

                    // Right-aligned quick controls: Help, Locale, Light/Dark, Sidebar/Topbar, AI Chat Dock
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("?")
                            .on_hover_text(self.catalog.tr("menu.help.center"))
                            .clicked()
                        {
                            self.help.open_tab(HelpTab::Quickstart);
                        }
                        let chat_tag = if self.chat_dock.open {
                            "Chat *"
                        } else {
                            "Chat"
                        };
                        if ui
                            .small_button(chat_tag)
                            .on_hover_text("Toggle AI Chat Dock (Ctrl+J)")
                            .clicked()
                        {
                            self.chat_dock.open = !self.chat_dock.open;
                            self.prefs.chat_dock_open = self.chat_dock.open;
                            self.persist_prefs();
                        }
                        let mut cur_loc = self.locale;
                        egui::ComboBox::from_id_salt("topbar_locale")
                            .width(56.0)
                            .selected_text(cur_loc.short_code())
                            .show_ui(ui, |ui| {
                                for loc in Locale::ALL {
                                    if ui
                                        .selectable_value(&mut cur_loc, loc, loc.display_name())
                                        .changed()
                                    {
                                        self.set_locale(cur_loc);
                                    }
                                }
                            });
                        if theme_toggle_button(ui, palette.is_light) {
                            self.skin.toggle_daylight();
                        }
                        let nav_tag = match self.prefs.nav_layout {
                            NavLayout::Sidebar => "Topbar",
                            NavLayout::Topbar => "Sidebar",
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
        let nav_items: [(ActiveView, &str, &str); 7] = [
            (ActiveView::Workspace, "WS", "ui.nav.workspace"),
            (ActiveView::BookScan, "BK", "ui.nav.book_scan"),
            (ActiveView::Compare, "DF", "ui.nav.compare"),
            (ActiveView::Corpus, "DB", "ui.nav.corpus"),
            (ActiveView::Chat, "AI", "ui.nav.chat"),
            (ActiveView::Log, "LG", "ui.nav.log"),
            (ActiveView::Settings, "ST", "ui.nav.settings"),
        ];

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

                        for (view, badge, key) in nav_items {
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
                            if resp.clicked() {
                                self.active_view = view;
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
                            for (view, _badge, key) in nav_items {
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
                                    self.active_view = view;
                                }
                            }
                        });
                    });
            }
        }
    }

    fn trigger_hardware_scan(&mut self) {
        let mode = self.selected_scan_mode.clone();
        let source = self.prefs.default_scan_source.clone();
        let duplex = self.prefs.duplex;
        self.busy_label = Some(format!("Scanning ({source}, {mode})..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.dispatch(Command::ScanCapture {
                    device_id: None,
                    source,
                    output_dir: None,
                    mode,
                    dpi: None,
                    duplex,
                })
                .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::ScanDone(res));
        });
    }

    fn trigger_photocopy(&mut self) {
        let mode = self.selected_scan_mode.clone();
        let source = self.prefs.default_scan_source.clone();
        let duplex = self.prefs.duplex;
        self.busy_label = Some(format!("Photocopying ({source}, {mode})..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.dispatch(Command::ScanPhotocopy {
                    device_id: None,
                    source,
                    mode,
                    dpi: None,
                    duplex,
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
                ui.horizontal(|ui| {
                    ui.heading(self.catalog.tr("ui.pages.header"));
                    if ui.button(self.catalog.tr("ui.action.scan_page")).clicked() {
                        self.trigger_hardware_scan();
                    }
                    if ui.button(self.catalog.tr("ui.action.photocopy")).clicked() {
                        self.trigger_photocopy();
                    }
                });
                ui.horizontal(|ui| {
                    ui.small(self.catalog.tr("ui.pages.drag_hint"));
                    if self.pages.iter().any(|p| p.selected)
                        && ui
                            .small_button(self.catalog.tr("ui.action.remove_selected"))
                            .clicked()
                    {
                        self.pages.retain(|p| !p.selected);
                        if self.active_page_idx >= self.pages.len() {
                            self.active_page_idx = self.pages.len().saturating_sub(1);
                        }
                    }
                });
                ui.separator();

                let mut reorder: Option<(usize, usize)> = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for idx in 0..self.pages.len() {
                        let is_active = idx == self.active_page_idx;
                        let card_label = self.pages[idx].label.clone();

                        let resp = ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut self.pages[idx].selected, "");
                                if let Some(tex) = &self.pages[idx].texture {
                                    ui.add(egui::Image::new(tex).max_size(egui::vec2(42.0, 56.0)));
                                }
                                let btn = ui.selectable_label(
                                    is_active,
                                    format!("p.{} {}", idx + 1, card_label),
                                );
                                if btn.clicked() {
                                    self.active_page_idx = idx;
                                }
                                btn
                            })
                            .inner
                        });

                        let card_resp = resp.inner.interact(egui::Sense::click_and_drag());
                        if card_resp.drag_started() {
                            self.drag_source_idx = Some(idx);
                        }
                        if card_resp.hovered() && ui.input(|i| i.pointer.any_released()) {
                            if let Some(src) = self.drag_source_idx {
                                if src != idx {
                                    reorder = Some((src, idx));
                                }
                            }
                            self.drag_source_idx = None;
                        }
                    }
                });

                if let Some((from, to)) = reorder {
                    if from < self.pages.len() && to < self.pages.len() {
                        let item = self.pages.remove(from);
                        self.pages.insert(to, item);
                        self.active_page_idx = to;
                    }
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
                self.active_view = ActiveView::Workspace;
                self.trigger_hardware_scan();
            }
            WelcomeAction::OpenFile => {
                self.show_welcome = false;
                self.active_view = ActiveView::Workspace;
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter(
                        "Documents & Images",
                        &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "pdf"],
                    )
                    .pick_file()
                {
                    self.add_page_from_path(ctx, p);
                }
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_background(&ctx);
        self.apply_theme(&ctx);
        Self::handle_zoom(&ctx);
        self.handle_shortcuts(&ctx);
        self.render_menu_bar(ui);
        self.render_nav(ui);
        if matches!(
            self.active_view,
            ActiveView::Workspace | ActiveView::BookScan
        ) {
            self.render_page_rail(ui);
        }
        let palette = self.skin.palette();
        let doc_chars = if self.active_page_idx < self.pages.len() {
            self.pages[self.active_page_idx].ocr_text.chars().count()
        } else {
            0
        };
        let has_active_page = self.active_page_idx < self.pages.len();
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
                if self.active_page_idx < self.pages.len() {
                    self.pages[self.active_page_idx].ocr_text = text;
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
            self.add_page_from_path(&ctx, path);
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
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(10)))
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
                if self.skin.animate_backdrop && self.skin.backdrop != BackdropStyle::Solid {
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                }
                match self.active_view {
                ActiveView::BookScan => {
                    let total_pages = self.pages.len();
                    let selected_count = self.pages.iter().filter(|p| p.selected).count();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(self.catalog.tr("ui.welcome.card_book"));
                        ui.separator();
                        ui.small(format!(
                            "{}: {} ({} selected)",
                            self.catalog.tr("ui.pages.header"),
                            total_pages,
                            selected_count
                        ));
                        ui.separator();
                        if ui
                            .button(self.catalog.tr("ui.action.browse_file"))
                            .clicked()
                        {
                            if let Some(files) = rfd::FileDialog::new()
                                .add_filter(
                                    "Book Scans & PDFs",
                                    &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "pdf"],
                                )
                                .pick_files()
                            {
                                for p in files {
                                    self.add_page_from_path(&ctx, p);
                                }
                            }
                        }
                        if ui
                            .button(self.catalog.tr("ui.action.export_multi_pdf"))
                            .clicked()
                        {
                            self.spawn_multi_searchable_pdf();
                        }
                        let split_auto_lbl =
                            self.catalog.tr("ui.settings.auto_split_spread").to_string();
                        let rtl_lbl = self.catalog.tr("ui.settings.book_rtl").to_string();
                        if ui
                            .checkbox(&mut self.prefs.auto_split_book_spread, &split_auto_lbl)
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
                            .button(self.catalog.tr("ui.action.export_epub"))
                            .clicked()
                            && !self.pages.is_empty()
                        {
                            let chapters: Vec<EpubChapter> = self
                                .pages
                                .iter()
                                .enumerate()
                                .filter(|(_, p)| selected_count == 0 || p.selected)
                                .map(|(i, p)| EpubChapter {
                                    title: format!("Page {} - {}", i + 1, p.label),
                                    text: p.ocr_text.clone(),
                                })
                                .collect();
                            if let Some(chosen) = rfd::FileDialog::new()
                                .add_filter("EPUB", &["epub"])
                                .set_file_name("book.epub")
                                .save_file()
                            {
                                let out = chosen.to_string_lossy().into_owned();
                                match self.engine.dispatch(Command::ExportEpub {
                                    title: self
                                        .pages
                                        .first()
                                        .map_or_else(|| "Book".to_string(), |p| p.label.clone()),
                                    author: "OCRCraft".to_string(),
                                    chapters,
                                    output_path: out,
                                    overwrite: true,
                                }) {
                                    Ok(CommandResult::Export(rep)) => {
                                        self.last_status =
                                            format!("Book EPUB exported -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                        }
                    });
                    ui.separator();

                    if self.active_page_idx < self.pages.len() {
                        let page_path = self.pages[self.active_page_idx]
                            .file_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|| self.pages[self.active_page_idx].label.clone());
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(self.catalog.tr("ui.action.run_ocr")).clicked() {
                                self.spawn_ocr_active_page();
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.split_spread"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::ImageSplitSpread {
                                    path: page_path.clone(),
                                    gutter_search_ratio: 0.2,
                                    trim_margin_px: 4,
                                }) {
                                    Ok(CommandResult::SplitSpread(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.left_path),
                                        );
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.right_path),
                                        );
                                        self.last_status = format!(
                                            "Book spread split at x={} -> left/right added",
                                            rep.split_x
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.clean_shadow"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::ImageCleanShadow {
                                    path: page_path.clone(),
                                    radius: 12,
                                }) {
                                    Ok(CommandResult::CleanShadow(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.output_path),
                                        );
                                        self.last_status =
                                            format!("Shadow cleaned -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.rotate")).clicked() {
                                match self.engine.dispatch(Command::ImageRotate {
                                    path: page_path,
                                    degrees: 90,
                                }) {
                                    Ok(CommandResult::Rotate(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.output_path),
                                        );
                                        self.last_status =
                                            format!("Rotated 90 -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                        });
                        ui.separator();
                        ui.columns(2, |cols| {
                            if let Some(tex) = &self.pages[self.active_page_idx].texture {
                                egui::ScrollArea::both().id_salt("book_img_scroll").show(
                                    &mut cols[0],
                                    |ui| {
                                        ui.add(egui::Image::new(tex).shrink_to_fit());
                                    },
                                );
                            }
                            cols[1].add(
                                egui::TextEdit::multiline(
                                    &mut self.pages[self.active_page_idx].ocr_text,
                                )
                                .desired_width(f32::INFINITY)
                                .desired_rows(20),
                            );
                        });
                    }
                }
                ActiveView::Workspace => {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(self.catalog.tr("ui.action.browse_file"))
                            .clicked()
                        {
                            if let Some(files) = rfd::FileDialog::new()
                                .add_filter(
                                    "Documents & Photos",
                                    &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "pdf"],
                                )
                                .pick_files()
                            {
                                for p in files {
                                    self.add_page_from_path(&ctx, p);
                                }
                            }
                        }
                        if ui.button(self.catalog.tr("ui.action.hot_folder")).clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                let inbox = folder.to_string_lossy().into_owned();
                                let eng_name = self.selected_engine.clone();
                                self.busy_label = Some("Running Hot Folder batch...".to_string());
                                let tx = self.bg_tx.clone();
                                std::thread::spawn(move || {
                                    let res = open_worker_engine().and_then(|mut eng| {
                                        eng.dispatch(Command::BatchProcessFolder {
                                            inbox_dir: inbox,
                                            output_dir: None,
                                            engine: eng_name,
                                            create_searchable_pdf: true,
                                            organize: true,
                                            move_processed: true,
                                        })
                                        .map_err(|e| e.to_string())
                                    });
                                    let _ = tx.send(BgResult::BatchDone(res));
                                });
                            }
                        }
                        ui.text_edit_singleline(&mut self.file_path_input);
                        if ui.button(self.catalog.tr("ui.action.load_file")).clicked() {
                            let p = PathBuf::from(self.file_path_input.trim());
                            if p.exists() {
                                self.add_page_from_path(&ctx, p);
                                self.file_path_input.clear();
                            } else {
                                self.last_status = "File path does not exist".to_string();
                            }
                        }
                        egui::ComboBox::from_id_salt("engine_select")
                            .selected_text(&self.selected_engine)
                            .show_ui(ui, |ui| {
                                for eng in [
                                    "auto",
                                    "winrt",
                                    "ollama-vlm",
                                    "mistral-ocr",
                                    "deepseek-api",
                                    "demo",
                                ] {
                                    ui.selectable_value(
                                        &mut self.selected_engine,
                                        eng.to_string(),
                                        eng,
                                    );
                                }
                            });
                        egui::ComboBox::from_id_salt("scan_mode_select")
                            .selected_text(&self.selected_scan_mode)
                            .show_ui(ui, |ui| {
                                for mode in [
                                    "document",
                                    "photo",
                                    "slide",
                                    "negative_color",
                                    "negative_bw",
                                ] {
                                    ui.selectable_value(
                                        &mut self.selected_scan_mode,
                                        mode.to_string(),
                                        mode,
                                    );
                                }
                            });
                    });
                    ui.separator();

                    if self.active_page_idx < self.pages.len() {
                        let page_path = self.pages[self.active_page_idx]
                            .file_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|| self.pages[self.active_page_idx].label.clone());
                        let page_title = self.pages[self.active_page_idx].label.clone();

                        ui.horizontal_wrapped(|ui| {
                            if ui.button(self.catalog.tr("ui.action.run_ocr")).clicked() {
                                self.spawn_ocr_active_page();
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_multi_pdf"))
                                .clicked()
                            {
                                self.spawn_multi_searchable_pdf();
                            }
                            if ui.button(self.catalog.tr("ui.action.rotate")).clicked() {
                                match self.engine.dispatch(Command::ImageRotate {
                                    path: page_path.clone(),
                                    degrees: 90,
                                }) {
                                    Ok(CommandResult::Rotate(rep)) => {
                                        let p = PathBuf::from(&rep.output_path);
                                        let id = self.pages[self.active_page_idx].id;
                                        self.pages[self.active_page_idx].texture =
                                            Self::load_texture(&ctx, &p, id);
                                        self.pages[self.active_page_idx].file_path = Some(p);
                                        self.last_status =
                                            format!("Rotated -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.split_spread"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::ImageSplitSpread {
                                    path: page_path.clone(),
                                    gutter_search_ratio: 0.2,
                                    trim_margin_px: 4,
                                }) {
                                    Ok(CommandResult::SplitSpread(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.left_path),
                                        );
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.right_path),
                                        );
                                        self.last_status = format!("Split at x={}", rep.split_x);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.clean_shadow"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::ImageCleanShadow {
                                    path: page_path.clone(),
                                    radius: 12,
                                }) {
                                    Ok(CommandResult::CleanShadow(rep)) => {
                                        let p = PathBuf::from(&rep.output_path);
                                        let id = self.pages[self.active_page_idx].id;
                                        self.pages[self.active_page_idx].texture =
                                            Self::load_texture(&ctx, &p, id);
                                        self.pages[self.active_page_idx].file_path = Some(p);
                                        self.last_status =
                                            format!("Cleaned -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.save_corpus"))
                                .clicked()
                            {
                                let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                let mut tags =
                                    ocrcraft_core::organizer::classify_document(&page_title, &txt)
                                        .suggested_tags;
                                tags.push("desktop".to_string());
                                match self.engine.dispatch(Command::CorpusRegister {
                                    title: page_title.clone(),
                                    source_path: page_path.clone(),
                                    ocr_text: txt,
                                    engine: self.pages[self.active_page_idx]
                                        .ocr_engine
                                        .clone()
                                        .unwrap_or_else(|| self.selected_engine.clone()),
                                    tags,
                                }) {
                                    Ok(CommandResult::CorpusItem(doc)) => {
                                        self.corpus_changed();
                                        self.last_status =
                                            format!("Saved to Corpus Depot ({})", doc.id);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.export_pdf")).clicked() {
                                if let Some(chosen) = rfd::FileDialog::new()
                                    .add_filter("PDF", &["pdf"])
                                    .set_file_name(format!("{page_title}.searchable.pdf"))
                                    .save_file()
                                {
                                    let out = chosen.to_string_lossy().into_owned();
                                    match self.engine.dispatch(Command::PdfCreateSearchable {
                                        image_path: page_path.clone(),
                                        output_path: out,
                                        engine: self.selected_engine.clone(),
                                        overwrite: true,
                                    }) {
                                        Ok(CommandResult::SearchablePdf(rep)) => {
                                            self.last_status = format!(
                                                "Searchable PDF ({}, {} spans) -> {}",
                                                rep.alignment_mode,
                                                rep.aligned_spans,
                                                rep.output_path
                                            );
                                        }
                                        Err(err) => self.last_status = err.to_string(),
                                        Ok(_) => {}
                                    }
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_docx"))
                                .clicked()
                            {
                                if let Some(chosen) = rfd::FileDialog::new()
                                    .add_filter("Word Document", &["docx"])
                                    .set_file_name(format!("{page_title}.docx"))
                                    .save_file()
                                {
                                    let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                    let out = chosen.to_string_lossy().into_owned();
                                    match self.engine.dispatch(Command::ExportDocx {
                                        text: txt,
                                        output_path: out,
                                        title: Some(page_title.clone()),
                                        overwrite: true,
                                    }) {
                                        Ok(CommandResult::Export(rep)) => {
                                            self.last_status =
                                                format!("Exported DOCX -> {}", rep.output_path);
                                        }
                                        Err(err) => self.last_status = err.to_string(),
                                        Ok(_) => {}
                                    }
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.export_rtf")).clicked() {
                                if let Some(chosen) = rfd::FileDialog::new()
                                    .add_filter("Rich Text", &["rtf"])
                                    .set_file_name(format!("{page_title}.rtf"))
                                    .save_file()
                                {
                                    let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                    let out = chosen.to_string_lossy().into_owned();
                                    match self.engine.dispatch(Command::ExportRtf {
                                        text: txt,
                                        output_path: out,
                                        title: Some(page_title.clone()),
                                        overwrite: true,
                                    }) {
                                        Ok(CommandResult::Export(rep)) => {
                                            self.last_status =
                                                format!("Exported RTF -> {}", rep.output_path);
                                        }
                                        Err(err) => self.last_status = err.to_string(),
                                        Ok(_) => {}
                                    }
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_xlsx"))
                                .clicked()
                            {
                                if let Some(chosen) = rfd::FileDialog::new()
                                    .add_filter("Excel Workbook", &["xlsx"])
                                    .set_file_name(format!("{page_title}.xlsx"))
                                    .save_file()
                                {
                                    let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                    let out = chosen.to_string_lossy().into_owned();
                                    match self.engine.dispatch(Command::ExportXlsx {
                                        text: txt,
                                        output_path: out,
                                        overwrite: true,
                                    }) {
                                        Ok(CommandResult::Export(rep)) => {
                                            self.last_status =
                                                format!("Exported XLSX -> {}", rep.output_path);
                                        }
                                        Err(err) => self.last_status = err.to_string(),
                                        Ok(_) => {}
                                    }
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_epub"))
                                .clicked()
                            {
                                if let Some(chosen) = rfd::FileDialog::new()
                                    .add_filter("EPUB", &["epub"])
                                    .set_file_name(format!("{page_title}.epub"))
                                    .save_file()
                                {
                                    let chapters: Vec<EpubChapter> = self
                                        .pages
                                        .iter()
                                        .enumerate()
                                        .map(|(i, p)| EpubChapter {
                                            title: format!("Page {} - {}", i + 1, p.label),
                                            text: p.ocr_text.clone(),
                                        })
                                        .collect();
                                    let out = chosen.to_string_lossy().into_owned();
                                    match self.engine.dispatch(Command::ExportEpub {
                                        title: page_title.clone(),
                                        author: "OCRCraft".to_string(),
                                        chapters,
                                        output_path: out,
                                        overwrite: true,
                                    }) {
                                        Ok(CommandResult::Export(rep)) => {
                                            self.last_status =
                                                format!("Exported EPUB -> {}", rep.output_path);
                                        }
                                        Err(err) => self.last_status = err.to_string(),
                                        Ok(_) => {}
                                    }
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.auto_organize"))
                                .clicked()
                            {
                                let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                match self.engine.dispatch(Command::OrganizeFile {
                                    title: page_title.clone(),
                                    text: txt,
                                    source_path: Some(page_path.clone()),
                                    archive_root: None,
                                }) {
                                    Ok(CommandResult::Organized(rep)) => {
                                        self.last_status = format!(
                                            "Filed [{}] -> {}",
                                            rep.category, rep.markdown_path
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.send_wikicraft"))
                                .clicked()
                            {
                                let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                match self.engine.dispatch(Command::WikiCraftPublish {
                                    title: page_title.clone(),
                                    ocr_text: txt,
                                    slug: None,
                                    source_path: Some(page_path.clone()),
                                    tags: Vec::new(),
                                }) {
                                    Ok(CommandResult::WikiPublish(rep)) => {
                                        self.last_status = format!(
                                            "WikiCraft [{}] ({}) -> {}",
                                            rep.slug, rep.delivered_via, rep.export_path
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.invert_negative"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::PhotoInvertNegative {
                                    path: page_path.clone(),
                                    color_mode: "c41".to_string(),
                                    gamma: 1.0,
                                }) {
                                    Ok(CommandResult::PhotoProcess(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.output_path),
                                        );
                                        self.last_status =
                                            format!("Inverted negative -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.split_bed")).clicked() {
                                match self.engine.dispatch(Command::PhotoSplitBed {
                                    path: page_path.clone(),
                                    min_area_ratio: 0.03,
                                    bg_tolerance: 24,
                                }) {
                                    Ok(CommandResult::BedSplit(rep)) => {
                                        let count = rep.crops.len();
                                        for crop in &rep.crops {
                                            self.add_page_from_path(
                                                &ctx,
                                                PathBuf::from(&crop.output_path),
                                            );
                                        }
                                        self.last_status =
                                            format!("Split {count} photo(s) from flatbed");
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.despeckle")).clicked() {
                                match self.engine.dispatch(Command::PhotoDespeckle {
                                    path: page_path.clone(),
                                    radius: 1,
                                }) {
                                    Ok(CommandResult::PhotoProcess(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.output_path),
                                        );
                                        self.last_status =
                                            format!("Despeckled -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.ir_clean")).clicked() {
                                if let Some(ir_chosen) = rfd::FileDialog::new()
                                    .add_filter("IR Scan Image", &["png", "tif", "tiff", "bmp", "jpg", "jpeg"])
                                    .pick_file()
                                {
                                    match self.engine.dispatch(Command::PhotoIrClean {
                                        path: page_path.clone(),
                                        ir_path: Some(ir_chosen.to_string_lossy().into_owned()),
                                        strength: "medium".to_string(),
                                        alpha_is_ir: false,
                                    }) {
                                        Ok(CommandResult::PhotoProcess(rep)) => {
                                            self.add_page_from_path(
                                                &ctx,
                                                PathBuf::from(&rep.output_path),
                                            );
                                            self.push_log(
                                                "INFO",
                                                format!("IR Clean -> {} ({})", rep.output_path, rep.notes),
                                            );
                                        }
                                        Err(err) => self.push_log("ERR", err.to_string()),
                                        Ok(_) => {}
                                    }
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.restore_fading"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::PhotoRestoreFading {
                                    path: page_path.clone(),
                                    strength: 0.8,
                                }) {
                                    Ok(CommandResult::PhotoProcess(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.output_path),
                                        );
                                        self.push_log(
                                            "INFO",
                                            format!("Restore Fading -> {}", rep.output_path),
                                        );
                                    }
                                    Err(err) => self.push_log("ERR", err.to_string()),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.reduce_grain"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::PhotoReduceGrain {
                                    path: page_path.clone(),
                                    strength: "medium".to_string(),
                                }) {
                                    Ok(CommandResult::PhotoProcess(rep)) => {
                                        self.add_page_from_path(
                                            &ctx,
                                            PathBuf::from(&rep.output_path),
                                        );
                                        self.push_log(
                                            "INFO",
                                            format!("Reduce Grain -> {}", rep.output_path),
                                        );
                                    }
                                    Err(err) => self.push_log("ERR", err.to_string()),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.send_photocraft"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::PhotoCraftSend {
                                    path: page_path.clone(),
                                    label: Some(page_title.clone()),
                                    dpi: None,
                                    film_mode: None,
                                }) {
                                    Ok(CommandResult::PhotoCraftHandoff(rep)) => {
                                        let msg = if rep.delivered_via == "photocraft-app" {
                                            format!(
                                                "Launched PhotoCraft with {}",
                                                rep.staged_image_path
                                            )
                                        } else {
                                            format!(
                                                "PhotoCraft not installed; staged in handoff folder: {}",
                                                rep.staged_image_path
                                            )
                                        };
                                        self.push_log("INFO", msg);
                                    }
                                    Err(err) => self.push_log("ERR", err.to_string()),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.send_lightcraft"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::LightCraftSend {
                                    path: page_path,
                                    label: Some(page_title),
                                    dpi: None,
                                    film_mode: None,
                                }) {
                                    Ok(CommandResult::PhotoCraftHandoff(rep)) => {
                                        let msg = if rep.delivered_via == "lightcraft-app" {
                                            format!(
                                                "Launched LightCraft with {}",
                                                rep.staged_image_path
                                            )
                                        } else {
                                            format!(
                                                "LightCraft not installed; staged in handoff folder: {}",
                                                rep.staged_image_path
                                            )
                                        };
                                        self.push_log("INFO", msg);
                                    }
                                    Err(err) => self.push_log("ERR", err.to_string()),
                                    Ok(_) => {}
                                }
                            }
                        });

                        ui.separator();
                        ui.columns(2, |cols| {
                            if let Some(tex) = &self.pages[self.active_page_idx].texture {
                                egui::ScrollArea::both().id_salt("img_scroll").show(
                                    &mut cols[0],
                                    |ui| {
                                        ui.add(egui::Image::new(tex).shrink_to_fit());
                                    },
                                );
                            }
                            cols[1].add(
                                egui::TextEdit::multiline(
                                    &mut self.pages[self.active_page_idx].ocr_text,
                                )
                                .desired_width(f32::INFINITY)
                                .desired_rows(20),
                            );
                        });
                    }
                }
                ActiveView::Compare => {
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
                            self.diff_output = format!(
                                "{:.2}% match\n\n{}",
                                rep.similarity_percent, rep.unified_diff
                            );
                        }
                    }
                    ui.add(
                        egui::TextEdit::multiline(&mut self.diff_output)
                            .desired_width(f32::INFINITY)
                            .desired_rows(10),
                    );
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
                            let p = PathBuf::from(&doc.source_path);
                            let id = self.next_page_id;
                            self.next_page_id = self.next_page_id.saturating_add(1);
                            let texture = if p.is_file() {
                                Self::load_texture(&ctx, &p, id)
                            } else {
                                None
                            };
                            self.pages.push(PageCard {
                                id,
                                label: doc.title.clone(),
                                file_path: if p.is_file() { Some(p) } else { None },
                                selected: false,
                                ocr_text: doc.ocr_text,
                                ocr_engine: Some(doc.engine),
                                texture,
                            });
                            self.active_page_idx = self.pages.len().saturating_sub(1);
                            self.active_view = ActiveView::Workspace;
                            self.push_log("INFO", format!("Opened '{}' in Workspace", doc.title));
                        }
                        CorpusAction::SendToCompareLeft(doc) => {
                            self.left_diff = doc.ocr_text;
                            self.active_view = ActiveView::Compare;
                            self.push_log("INFO", format!("Loaded '{}' into Compare (Left)", doc.title));
                        }
                        CorpusAction::SendToCompareRight(doc) => {
                            self.right_diff = doc.ocr_text;
                            self.active_view = ActiveView::Compare;
                            self.push_log("INFO", format!("Loaded '{}' into Compare (Right)", doc.title));
                        }
                        CorpusAction::AskAi(doc) => {
                            let id = self.next_page_id;
                            self.next_page_id = self.next_page_id.saturating_add(1);
                            self.pages.push(PageCard {
                                id,
                                label: doc.title.clone(),
                                file_path: None,
                                selected: false,
                                ocr_text: doc.ocr_text,
                                ocr_engine: Some(doc.engine),
                                texture: None,
                            });
                            self.active_page_idx = self.pages.len().saturating_sub(1);
                            self.chat_dock.open = true;
                            self.prefs.chat_dock_open = true;
                            self.persist_prefs();
                            self.push_log("INFO", format!("Attached '{}' to AI Chat Dock", doc.title));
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
                                        self.push_log("INFO", format!("Exported DOCX -> {}", rep.output_path));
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
                                        self.push_log("INFO", format!("Exported RTF -> {}", rep.output_path));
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
                                    Err(e) => self.push_log("ERR", format!("MD write failed: {e}")),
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
                                        format!("WikiCraft ({}) -> {}", rep.delivered_via, rep.slug),
                                    );
                                }
                                Err(err) => self.push_log("ERR", err.to_string()),
                                Ok(_) => {}
                            }
                        }
                        CorpusAction::DeleteDoc(id) => match self.engine.delete_corpus_doc(&id) {
                            Ok(true) => {
                                self.refresh_corpus();
                                self.push_log("INFO", format!("Deleted corpus document {id}"));
                            }
                            Ok(false) => self.push_log("WARN", format!("Document not found: {id}")),
                            Err(err) => self.push_log("ERR", err.to_string()),
                        },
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
                            self.active_view = ActiveView::Workspace;
                        }
                    });
                }
                ActiveView::Log => {
                    let clear_lbl = self.catalog.tr("ui.log.clear").to_string();
                    let open_lbl = self.catalog.tr("ui.log.open_scans").to_string();
                    ui.horizontal(|ui| {
                        if ui.button(&open_lbl).clicked() {
                            if let Ok(base) = std::env::var("LOCALAPPDATA") {
                                let dir = PathBuf::from(base).join("ocrcraft").join("scans");
                                let _ = std::fs::create_dir_all(&dir);
                                #[cfg(target_os = "windows")]
                                {
                                    let _ = std::process::Command::new("explorer.exe")
                                        .arg(&dir)
                                        .spawn();
                                }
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
                }
                ActiveView::Settings => {
                    let title_lbl = self.catalog.tr("ui.settings.title").to_string();
                    let theme_lbl = self.catalog.tr("ui.settings.theme").to_string();
                    let lang_lbl = self.catalog.tr("ui.settings.language").to_string();
                    let eng_lbl = self.catalog.tr("ui.settings.default_engine").to_string();
                    let mode_lbl = self.catalog.tr("ui.settings.default_scan_mode").to_string();
                    let src_lbl = self.catalog.tr("ui.settings.scan_source").to_string();
                    let duplex_lbl = self.catalog.tr("ui.settings.duplex").to_string();
                    let split_lbl = self.catalog.tr("ui.settings.auto_split_spread").to_string();
                    let rtl_lbl = self.catalog.tr("ui.settings.book_rtl").to_string();
                    let auto_ocr_lbl = self.catalog.tr("ui.settings.auto_ocr").to_string();
                    let welcome_lbl = self.catalog.tr("ui.welcome.show_on_startup").to_string();
                    let llm_hdr = self.catalog.tr("ui.settings.llm_header").to_string();
                    let host_lbl = self.catalog.tr("ui.settings.ollama_host").to_string();
                    let model_lbl = self.catalog.tr("ui.settings.ollama_model").to_string();
                    let test_lbl = self.catalog.tr("ui.settings.test_ollama").to_string();
                    let escl_lbl = self.catalog.tr("ui.settings.escl_url").to_string();
                    let save_lbl = self.catalog.tr("ui.settings.save").to_string();

                    ui.heading(&title_lbl);
                    ui.separator();

                    let nav_layout_lbl = self.catalog.tr("ui.settings.nav_layout").to_string();
                    let _ = &theme_lbl;
                    skin_settings_card(ui, &mut self.skin);
                    ui.add_space(8.0);
                    skin_card(ui, &palette, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(&nav_layout_lbl);
                            if ui
                                .selectable_value(
                                    &mut self.prefs.nav_layout,
                                    NavLayout::Sidebar,
                                    "Sidebar",
                                )
                                .changed()
                            {
                                self.persist_prefs();
                            }
                            if ui
                                .selectable_value(
                                    &mut self.prefs.nav_layout,
                                    NavLayout::Topbar,
                                    "Topbar",
                                )
                                .changed()
                            {
                                self.persist_prefs();
                            }
                        });
                    });
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(&lang_lbl);
                        let mut picked = self.locale;
                        egui::ComboBox::from_id_salt("settings_locale")
                            .selected_text(self.locale.display_name())
                            .show_ui(ui, |ui| {
                                for loc in Locale::ALL {
                                    ui.selectable_value(&mut picked, loc, loc.display_name());
                                }
                            });
                        if picked != self.locale {
                            self.set_locale(picked);
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label(&eng_lbl);
                        egui::ComboBox::from_id_salt("settings_engine")
                            .selected_text(&self.prefs.default_engine)
                            .show_ui(ui, |ui| {
                                for eng in [
                                    "auto",
                                    "winrt",
                                    "ollama-vlm",
                                    "mistral-ocr",
                                    "deepseek-api",
                                    "demo",
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.prefs.default_engine,
                                            eng.to_string(),
                                            eng,
                                        )
                                        .changed()
                                    {
                                        self.selected_engine = eng.to_string();
                                        self.persist_prefs();
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label(&mode_lbl);
                        egui::ComboBox::from_id_salt("settings_scan_mode")
                            .selected_text(&self.prefs.default_scan_mode)
                            .show_ui(ui, |ui| {
                                for mode in [
                                    "document",
                                    "photo",
                                    "slide",
                                    "negative_color",
                                    "negative_bw",
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.prefs.default_scan_mode,
                                            mode.to_string(),
                                            mode,
                                        )
                                        .changed()
                                    {
                                        self.selected_scan_mode = mode.to_string();
                                        self.persist_prefs();
                                    }
                                }
                            });
                    });

                    if ui
                        .checkbox(&mut self.prefs.auto_ocr_after_scan, &auto_ocr_lbl)
                        .changed()
                    {
                        self.persist_prefs();
                    }
                    ui.horizontal(|ui| {
                        ui.label(&src_lbl);
                        egui::ComboBox::from_id_salt("settings_scan_source")
                            .selected_text(&self.prefs.default_scan_source)
                            .show_ui(ui, |ui| {
                                for src in ["default", "flatbed", "feeder", "auto"] {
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
                    });
                    if ui.checkbox(&mut self.prefs.duplex, &duplex_lbl).changed() {
                        self.persist_prefs();
                    }
                    if ui
                        .checkbox(&mut self.prefs.auto_split_book_spread, &split_lbl)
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
                        .checkbox(&mut self.prefs.show_welcome_on_startup, &welcome_lbl)
                        .changed()
                    {
                        self.persist_prefs();
                    }

                    ui.separator();
                    ui.strong(&llm_hdr);
                    ui.horizontal(|ui| {
                        ui.label(&host_lbl);
                        ui.text_edit_singleline(&mut self.prefs.ollama_host);
                    });
                    ui.horizontal(|ui| {
                        ui.label(&model_lbl);
                        ui.text_edit_singleline(&mut self.prefs.ollama_model);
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
                        ui.text_edit_singleline(&mut self.prefs.escl_scanner_url);
                    });

                    ui.add_space(6.0);
                    if ui.button(&save_lbl).clicked() {
                        self.persist_prefs();
                        self.push_log("INFO", "Settings saved");
                    }
                }
            }
        });
    }
}

#[cfg(target_os = "windows")]
fn install_system_fallback_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        ("win_cjk_zh", r"C:\Windows\Fonts\msyh.ttc"),
        ("win_cjk_ja", r"C:\Windows\Fonts\meiryo.ttc"),
        ("win_cjk_ko", r"C:\Windows\Fonts\malgun.ttf"),
    ];
    let mut added = Vec::new();
    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes).into());
            added.push(name.to_owned());
        }
    }
    if !added.is_empty() {
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.extend(added.clone());
        }
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            fam.extend(added);
        }
        ctx.set_fonts(fonts);
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OCRCraft",
        options,
        Box::new(|cc| {
            #[cfg(target_os = "windows")]
            install_system_fallback_fonts(&cc.egui_ctx);
            OcrCraftApp::new()
                .map(|app| Box::new(app) as Box<dyn eframe::App>)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
        }),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn glyph_allowlist_forbids_tofu_symbols() {
        let src = include_str!("main.rs");
        for ch in src.chars() {
            assert!(
                ch.is_ascii() || matches!(ch, '\u{00B0}' | '\u{00D7}' | '\u{00B7}' | '\u{2026}'),
                "disallowed non-ASCII glyph in egui source: U+{:04X}",
                ch as u32
            );
        }
    }
}
