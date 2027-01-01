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

mod bg_worker;
mod chat_dock;
mod check_ui;
mod chrome_ui;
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
mod views_ui;
mod watch_ui;
mod welcome;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use ocrcraft_core::corpus::CorpusDocument;
use ocrcraft_core::ocr_winrt::OcrLanguage;
use ocrcraft_core::page_images::page_images;
use ocrcraft_core::page_text::save_upright;
use ocrcraft_core::{Command, CommandResult, OcrCraftEngine};

use craft_biz_ui::i18n::{AppLocale, LocaleState};

use crate::chat_dock::{ChatDockAction, ChatDockState};
use crate::corpus_ui::CorpusUiState;
use crate::help::HelpState;
use crate::i18n::{Catalog, Locale};
use crate::prefs::{default_prefs_path, load_prefs, save_prefs, AppPrefs};
use crate::scan_desk::{PageCard, PagePile, PhotoKind, ScanDesk};
use crate::theme::{status_led, SkinState};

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

        self.render_central_view(ui, &ctx, &palette);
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
mod tests_app;
