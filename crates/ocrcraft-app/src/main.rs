#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

mod i18n;

use std::path::PathBuf;

use eframe::egui;
use ocrcraft_core::export::EpubChapter;
use ocrcraft_core::{Command, CommandResult, OcrCraftEngine};

use crate::i18n::{Catalog, Locale};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Workspace,
    BookScan,
    Compare,
    Corpus,
}

struct PageCard {
    id: u64,
    label: String,
    file_path: Option<PathBuf>,
    selected: bool,
    ocr_text: String,
    texture: Option<egui::TextureHandle>,
}

struct OcrCraftApp {
    engine: OcrCraftEngine,
    catalog: Catalog,
    dark_mode: bool,
    show_welcome: bool,
    show_welcome_on_startup: bool,
    active_view: ActiveView,
    selected_engine: String,
    selected_scan_mode: String,
    file_path_input: String,
    corpus_query: String,
    pages: Vec<PageCard>,
    active_page_idx: usize,
    drag_source_idx: Option<usize>,
    next_page_id: u64,
    scanner_count: usize,
    left_diff: String,
    right_diff: String,
    diff_output: String,
    last_status: String,
}

impl OcrCraftApp {
    fn new() -> Result<Self, ocrcraft_core::CoreError> {
        let mut engine = if let Ok(base) = std::env::var("LOCALAPPDATA") {
            let db = PathBuf::from(base).join("ocrcraft").join("corpus.db");
            OcrCraftEngine::open_persistent(&db).or_else(|_| OcrCraftEngine::new())?
        } else {
            OcrCraftEngine::new()?
        };

        let scanner_count = match engine.dispatch(Command::ScanList) {
            Ok(CommandResult::Scanners(inv)) => inv.devices.len(),
            _ => 0,
        };

        Ok(Self {
            engine,
            catalog: Catalog::load(Locale::from_env()),
            dark_mode: true,
            show_welcome: true,
            show_welcome_on_startup: true,
            active_view: ActiveView::Workspace,
            selected_engine: "auto".to_string(),
            selected_scan_mode: "document".to_string(),
            file_path_input: String::new(),
            corpus_query: String::new(),
            pages: Vec::new(),
            active_page_idx: 0,
            drag_source_idx: None,
            next_page_id: 1,
            scanner_count,
            left_diff: String::new(),
            right_diff: String::new(),
            diff_output: String::new(),
            last_status: String::new(),
        })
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
            match ocrcraft_core::pdf::rasterize_pdf_pages(&path.to_string_lossy(), 150.0, &out_dir)
            {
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
                            texture,
                        });
                    }
                    self.active_page_idx = self.pages.len().saturating_sub(1);
                    self.last_status = format!("Rasterized {count} PDF page(s) from {stem}.pdf");
                }
                Err(err) => {
                    self.last_status = format!("PDF load failed: {err}");
                }
            }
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
            texture,
        });
        self.active_page_idx = self.pages.len().saturating_sub(1);
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        if self.dark_mode {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = egui::Color32::from_rgb(10, 13, 18);
            visuals.window_fill = egui::Color32::from_rgb(16, 26, 46);
            visuals.override_text_color = Some(egui::Color32::from_rgb(245, 247, 250));
            ctx.set_visuals(visuals);
        } else {
            ctx.set_visuals(egui::Visuals::light());
        }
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

    fn render_menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("menu_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(self.catalog.tr("menu.file"), |ui| {
                    if ui.button(self.catalog.tr("menu.file.welcome")).clicked() {
                        self.show_welcome = true;
                        ui.close();
                    }
                    if ui.button(self.catalog.tr("menu.file.quit")).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button(self.catalog.tr("menu.edit"), |_| {});
                ui.menu_button(self.catalog.tr("menu.view"), |ui| {
                    if ui.button(self.catalog.tr("menu.view.zoom_reset")).clicked() {
                        ctx.set_zoom_factor(1.0);
                        ui.close();
                    }
                    if ui.button(self.catalog.tr("menu.view.theme")).clicked() {
                        self.dark_mode = !self.dark_mode;
                        ui.close();
                    }
                });
                let menu_scan = self.catalog.tr("menu.scan").to_string();
                let scan_btn = self.catalog.tr("ui.action.scan_page").to_string();
                ui.menu_button(menu_scan, |ui| {
                    if ui.button(&scan_btn).clicked() {
                        self.trigger_hardware_scan(&ctx);
                        ui.close();
                    }
                });
                ui.menu_button(self.catalog.tr("menu.document"), |_| {});
                ui.menu_button(self.catalog.tr("menu.export"), |_| {});
                ui.menu_button(self.catalog.tr("menu.window"), |_| {});
                ui.menu_button(self.catalog.tr("menu.help"), |ui| {
                    if ui.button(self.catalog.tr("menu.help.about")).clicked() {
                        self.show_welcome = true;
                        ui.close();
                    }
                });
            });
        });
    }

    fn trigger_hardware_scan(&mut self, ctx: &egui::Context) {
        match self.engine.dispatch(Command::ScanCapture {
            device_id: None,
            source: "default".to_string(),
            output_dir: None,
            mode: self.selected_scan_mode.clone(),
            dpi: None,
        }) {
            Ok(CommandResult::ScanCapture(rep)) => {
                for f in &rep.files {
                    self.add_page_from_path(ctx, PathBuf::from(f));
                }
                self.last_status =
                    format!("Scanned {} file(s) -> {}", rep.files.len(), rep.output_dir);
            }
            Err(err) => {
                self.last_status = err.to_string();
            }
            Ok(_) => {}
        }
    }

    fn render_page_rail(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::left("page_rail")
            .resizable(true)
            .default_size(240.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(self.catalog.tr("ui.pages.header"));
                    if ui.button(self.catalog.tr("ui.action.scan_page")).clicked() {
                        self.trigger_hardware_scan(&ctx);
                    }
                });
                ui.small(self.catalog.tr("ui.pages.drag_hint"));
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
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_welcome = false;
            return;
        }
        let avail_engines = self.engine.engines().iter().filter(|e| e.available).count();
        let corpus_count = match self.engine.dispatch(Command::SystemStatus) {
            Ok(CommandResult::Status { corpus_count, .. }) => corpus_count,
            _ => 0,
        };

        egui::Window::new(self.catalog.tr("ui.welcome.title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(self.catalog.tr("product.tagline"));
                ui.add_space(6.0);
                // 3 live readiness pills
                ui.horizontal(|ui| {
                    ui.small(format!(
                        "{}: {}",
                        self.catalog.tr("ui.status.engines"),
                        avail_engines
                    ));
                    ui.separator();
                    ui.small(format!(
                        "{}: {}",
                        self.catalog.tr("ui.status.scanner"),
                        self.scanner_count
                    ));
                    ui.separator();
                    ui.small(format!(
                        "{}: {}",
                        self.catalog.tr("ui.status.corpus"),
                        corpus_count
                    ));
                });
                ui.add_space(8.0);
                // 3 one-click starter cards
                ui.horizontal(|ui| {
                    if ui.button(self.catalog.tr("ui.welcome.card_ocr")).clicked() {
                        self.active_view = ActiveView::Workspace;
                        self.show_welcome = false;
                    }
                    if ui.button(self.catalog.tr("ui.welcome.card_book")).clicked() {
                        self.active_view = ActiveView::BookScan;
                        self.show_welcome = false;
                    }
                    if ui.button(self.catalog.tr("ui.welcome.card_diff")).clicked() {
                        self.active_view = ActiveView::Compare;
                        self.show_welcome = false;
                    }
                });
                ui.add_space(8.0);
                ui.checkbox(
                    &mut self.show_welcome_on_startup,
                    self.catalog.tr("ui.welcome.show_on_startup"),
                );
                if ui.button(self.catalog.tr("ui.action.close")).clicked() {
                    self.show_welcome = false;
                }
            });
    }
}

impl eframe::App for OcrCraftApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        Self::handle_zoom(&ctx);
        self.render_menu_bar(ui);
        self.render_page_rail(ui);
        self.render_welcome(&ctx);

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

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (view, key) in [
                    (ActiveView::Workspace, "ui.nav.workspace"),
                    (ActiveView::BookScan, "ui.nav.book_scan"),
                    (ActiveView::Compare, "ui.nav.compare"),
                    (ActiveView::Corpus, "ui.nav.corpus"),
                ] {
                    if ui
                        .selectable_label(self.active_view == view, self.catalog.tr(key))
                        .clicked()
                    {
                        self.active_view = view;
                    }
                }
            });
            ui.separator();

            match self.active_view {
                ActiveView::Workspace | ActiveView::BookScan => {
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
                                match self.engine.dispatch(Command::BatchProcessFolder {
                                    inbox_dir: folder.to_string_lossy().into_owned(),
                                    output_dir: None,
                                    engine: self.selected_engine.clone(),
                                    create_searchable_pdf: true,
                                    organize: true,
                                    move_processed: true,
                                }) {
                                    Ok(CommandResult::Batch(rep)) => {
                                        self.last_status = format!(
                                            "Hot Folder: {} processed, {} failed, {} skipped -> {}",
                                            rep.processed_count,
                                            rep.failed_count,
                                            rep.skipped_count,
                                            rep.output_dir
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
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
                                match self.engine.dispatch(Command::OcrProcess {
                                    path: page_path.clone(),
                                    engine: self.selected_engine.clone(),
                                }) {
                                    Ok(CommandResult::Ocr {
                                        text,
                                        engine,
                                        words,
                                        ..
                                    }) => {
                                        self.pages[self.active_page_idx].ocr_text = text;
                                        self.last_status = format!(
                                            "OCR complete via {engine} ({} words)",
                                            words.len()
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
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
                                match self.engine.dispatch(Command::CorpusRegister {
                                    title: page_title.clone(),
                                    source_path: page_path.clone(),
                                    ocr_text: txt,
                                    engine: self.selected_engine.clone(),
                                    tags: vec!["desktop".to_string()],
                                }) {
                                    Ok(CommandResult::CorpusItem(doc)) => {
                                        self.last_status =
                                            format!("Saved to Corpus Depot ({})", doc.id);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.export_pdf")).clicked() {
                                let out = format!("{page_path}.searchable.pdf");
                                match self.engine.dispatch(Command::PdfCreateSearchable {
                                    image_path: page_path.clone(),
                                    output_path: out.clone(),
                                    engine: self.selected_engine.clone(),
                                }) {
                                    Ok(CommandResult::SearchablePdf(rep)) => {
                                        self.last_status = format!(
                                            "Searchable PDF ({}, {} spans) -> {}",
                                            rep.alignment_mode, rep.aligned_spans, rep.output_path
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_docx"))
                                .clicked()
                            {
                                let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                let out = format!("{page_path}.docx");
                                match self.engine.dispatch(Command::ExportDocx {
                                    text: txt,
                                    output_path: out,
                                    title: Some(page_title.clone()),
                                }) {
                                    Ok(CommandResult::Export(rep)) => {
                                        self.last_status =
                                            format!("Exported DOCX -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui.button(self.catalog.tr("ui.action.export_rtf")).clicked() {
                                let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                let out = format!("{page_path}.rtf");
                                match self.engine.dispatch(Command::ExportRtf {
                                    text: txt,
                                    output_path: out,
                                    title: Some(page_title.clone()),
                                }) {
                                    Ok(CommandResult::Export(rep)) => {
                                        self.last_status =
                                            format!("Exported RTF -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_xlsx"))
                                .clicked()
                            {
                                let txt = self.pages[self.active_page_idx].ocr_text.clone();
                                let out = format!("{page_path}.xlsx");
                                match self.engine.dispatch(Command::ExportXlsx {
                                    text: txt,
                                    output_path: out,
                                }) {
                                    Ok(CommandResult::Export(rep)) => {
                                        self.last_status =
                                            format!("Exported XLSX -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
                                }
                            }
                            if ui
                                .button(self.catalog.tr("ui.action.export_epub"))
                                .clicked()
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
                                let out = format!("{page_path}.epub");
                                match self.engine.dispatch(Command::ExportEpub {
                                    title: page_title.clone(),
                                    author: "OCRCraft".to_string(),
                                    chapters,
                                    output_path: out,
                                }) {
                                    Ok(CommandResult::Export(rep)) => {
                                        self.last_status =
                                            format!("Exported EPUB -> {}", rep.output_path);
                                    }
                                    Err(err) => self.last_status = err.to_string(),
                                    Ok(_) => {}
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
                            if ui
                                .button(self.catalog.tr("ui.action.send_photocraft"))
                                .clicked()
                            {
                                match self.engine.dispatch(Command::PhotoCraftSend {
                                    path: page_path,
                                    label: Some(page_title),
                                    dpi: None,
                                    film_mode: None,
                                }) {
                                    Ok(CommandResult::PhotoCraftHandoff(rep)) => {
                                        self.last_status = format!(
                                            "PhotoCraft ({}) -> {}",
                                            rep.delivered_via, rep.staged_image_path
                                        );
                                    }
                                    Err(err) => self.last_status = err.to_string(),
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
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.corpus_query);
                        let _ = ui.button(self.catalog.tr("ui.action.search"));
                    });
                    ui.separator();
                    let docs = self.engine.dispatch(Command::CorpusSearch {
                        query: self.corpus_query.clone(),
                    });
                    if let Ok(CommandResult::CorpusItems { documents }) = docs {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for doc in documents {
                                ui.group(|ui| {
                                    ui.strong(format!("{} - {}", doc.id, doc.title));
                                    ui.small(&doc.source_path);
                                    let preview: String = doc.ocr_text.chars().take(180).collect();
                                    ui.label(preview);
                                });
                            }
                        });
                    }
                }
            }

            if !self.last_status.is_empty() {
                ui.separator();
                ui.small(&self.last_status);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "OCRCraft",
        options,
        Box::new(|_cc| {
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
