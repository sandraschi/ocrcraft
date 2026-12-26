//! Layout and actions of the Doc, Book and Photo Scan pages.

use std::path::PathBuf;

use eframe::egui;
use ocrcraft_core::export::EpubChapter;
use ocrcraft_core::{Command, CommandResult};

use crate::photo_repair::{despeckle, invert, reduce_grain, restore_fading};
use crate::photo_ui::{draw_compare, photo_room};
use crate::scan_desk::{PageCard, PhotoKind, ScanDesk};
use crate::theme::{name_control, skin_card, warn_color, SkinPalette};
use crate::{open_worker_engine, BgResult, OcrCraftApp};

pub(crate) const ENGINES: [&str; 5] =
    ["auto", "winrt", "ollama-vlm", "mistral-ocr", "deepseek-api"];

impl OcrCraftApp {
    pub(crate) fn draw_scan_desk(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if self.desk == ScanDesk::Photo {
            // The folder panel can push the picture below a small window.
            egui::ScrollArea::vertical()
                .id_salt("photo_page")
                .auto_shrink(false)
                .show(ui, |ui| self.draw_desk_content(ui, palette));
        } else {
            self.draw_desk_content(ui, palette);
        }
    }

    fn draw_desk_content(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        skin_card(ui, palette, |ui| self.draw_capture_row(ui, palette));
        ui.add_space(8.0);
        if self.pile().active().is_none() {
            let hint = match (self.desk, self.photo_kind) {
                (ScanDesk::Doc, _) => "ui.scan.doc_hint",
                (ScanDesk::Book, _) => "ui.scan.book_hint",
                (ScanDesk::Photo, PhotoKind::Prints) => "ui.scan.prints_hint",
                (ScanDesk::Photo, PhotoKind::Film) => "ui.scan.film_open_hint",
            };
            skin_card(ui, palette, |ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new(self.catalog.tr(hint)).size(14.0));
                ui.add_space(16.0);
            });
            return;
        }
        skin_card(ui, palette, |ui| {
            ui.horizontal_wrapped(|ui| match self.desk {
                ScanDesk::Doc => self.draw_doc_actions(ui),
                ScanDesk::Book => self.draw_book_actions(ui),
                ScanDesk::Photo => self.draw_photo_actions(ui),
            });
        });
        ui.add_space(8.0);
        self.draw_preview(ui, palette);
    }

    /// Scan and open buttons, plus the few settings that belong to this page.
    fn draw_capture_row(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let film = self.desk == ScanDesk::Photo && self.photo_kind == PhotoKind::Film;
        if self.desk == ScanDesk::Photo {
            ui.horizontal(|ui| {
                for (kind, key) in [
                    (PhotoKind::Prints, "ui.scan.prints"),
                    (PhotoKind::Film, "ui.scan.film"),
                ] {
                    let label = egui::RichText::new(self.catalog.tr(key))
                        .size(14.0)
                        .strong();
                    ui.selectable_value(&mut self.photo_kind, kind, label);
                }
            });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            if !film {
                let key = match self.desk {
                    ScanDesk::Doc => "ui.action.scan_page",
                    ScanDesk::Book => "ui.scan.scan_book",
                    ScanDesk::Photo => "ui.scan.scan_photos",
                };
                let label = egui::RichText::new(self.catalog.tr(key))
                    .size(16.0)
                    .strong()
                    .color(palette.tokens().on_accent);
                let button = egui::Button::new(label)
                    .fill(palette.accent_a)
                    .corner_radius(egui::CornerRadius::same(6))
                    .min_size(egui::vec2(150.0, 34.0));
                if ui.add_enabled(!self.scanning, button).clicked() {
                    self.trigger_hardware_scan();
                }
            }
            if ui.button(self.catalog.tr("ui.scan.open_files")).clicked() {
                self.pick_files(ui.ctx());
            }
            if self.desk == ScanDesk::Doc {
                let copy = egui::Button::new(self.catalog.tr("ui.action.photocopy"));
                if ui.add_enabled(!self.scanning, copy).clicked() {
                    self.trigger_photocopy();
                }
                if ui.button(self.catalog.tr("ui.action.hot_folder")).clicked() {
                    self.run_hot_folder();
                }
            }
            if self.desk.reads_text() {
                let list = egui::ComboBox::from_id_salt("engine_select")
                    .selected_text(&self.selected_engine)
                    .show_ui(ui, |ui| {
                        for eng in ENGINES {
                            ui.selectable_value(&mut self.selected_engine, eng.to_string(), eng);
                        }
                    });
                name_control(
                    &list.response,
                    self.catalog.tr("ui.settings.default_engine"),
                );
                match self.selected_engine.as_str() {
                    "auto" | "winrt" => self.draw_language_choice(ui, "scan_language"),
                    "mistral-ocr" | "deepseek-api" => {
                        let note = self.catalog.tr("ui.scan.sends_pages");
                        ui.colored_label(warn_color(palette), note);
                    }
                    _ => {}
                }
            }
        });
        if self.desk == ScanDesk::Doc {
            ui.add_space(4.0);
            self.draw_watch(ui);
        }
        if self.desk == ScanDesk::Book {
            ui.horizontal_wrapped(|ui| {
                let split_lbl = self.catalog.tr("ui.settings.auto_split_spread");
                let split = ui.checkbox(&mut self.prefs.auto_split_book_spread, split_lbl);
                let rtl_lbl = self.catalog.tr("ui.settings.book_rtl");
                let rtl = ui.checkbox(&mut self.prefs.book_rtl_order, rtl_lbl);
                if split.changed() || rtl.changed() {
                    self.persist_prefs();
                }
            });
        }
        if film {
            ui.add_space(4.0);
            ui.label(self.catalog.tr("ui.scan.film_hint"));
        }
        if self.desk == ScanDesk::Photo {
            ui.add_space(4.0);
            self.draw_folder_repair(ui);
        }
    }

    /// Language of the text for the Windows reader. Only installed languages can be chosen.
    pub(crate) fn draw_language_choice(&mut self, ui: &mut egui::Ui, id: &str) {
        ui.label(self.catalog.tr("ui.scan.language"));
        let any = self.catalog.tr("ui.scan.language_any");
        let current = &self.prefs.ocr_language;
        let name = |tag: &str| {
            let known = self.ocr_languages.iter().find(|l| l.tag == tag);
            known.map_or(tag, |l| l.name.as_str()).to_string()
        };
        let shown = if current.is_empty() {
            any.to_string()
        } else {
            name(current)
        };
        let mut picked = current.clone();
        egui::ComboBox::from_id_salt(id)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut picked, String::new(), any);
                for language in &self.ocr_languages {
                    ui.selectable_value(&mut picked, language.tag.clone(), &language.name);
                }
            })
            .response
            .on_hover_text(self.catalog.tr("ui.scan.language_hint"));
        if picked != self.prefs.ocr_language {
            self.prefs.ocr_language = picked;
            self.persist_prefs();
        }
    }

    /// The chosen language, or none for the languages of the Windows user.
    pub(crate) fn ocr_language(&self) -> Option<String> {
        Some(self.prefs.ocr_language.clone()).filter(|l| !l.is_empty())
    }

    fn draw_doc_actions(&mut self, ui: &mut egui::Ui) {
        if ui.button(self.catalog.tr("ui.action.run_ocr")).clicked() {
            self.spawn_ocr_active_page();
        }
        self.draw_rotate(ui);
        if ui
            .button(self.catalog.tr("ui.action.save_corpus"))
            .clicked()
        {
            self.save_active_to_depot();
        }
        ui.menu_button(self.catalog.tr("menu.export").to_string(), |ui| {
            if ui.button(self.catalog.tr("ui.action.export_pdf")).clicked() {
                self.export_searchable_pdf(false);
                ui.close();
            }
            self.draw_multi_pdf(ui);
            if ui
                .button(self.catalog.tr("ui.action.export_docx"))
                .clicked()
            {
                self.export_active("Word", "docx", |page, output_path| Command::ExportDocx {
                    text: page.ocr_text.clone(),
                    output_path,
                    title: Some(page.label.clone()),
                    overwrite: true,
                });
                ui.close();
            }
            if ui.button(self.catalog.tr("ui.action.export_rtf")).clicked() {
                self.export_active("Rich Text", "rtf", |page, output_path| Command::ExportRtf {
                    text: page.ocr_text.clone(),
                    output_path,
                    title: Some(page.label.clone()),
                    overwrite: true,
                });
                ui.close();
            }
            if ui
                .button(self.catalog.tr("ui.action.export_xlsx"))
                .clicked()
            {
                self.export_active("Excel", "xlsx", |page, output_path| Command::ExportXlsx {
                    text: page.ocr_text.clone(),
                    output_path,
                    overwrite: true,
                });
                ui.close();
            }
        });
        if ui
            .button(self.catalog.tr("ui.action.auto_organize"))
            .clicked()
        {
            self.organize_active();
        }
        if ui
            .button(self.catalog.tr("ui.action.send_wikicraft"))
            .clicked()
        {
            self.publish_active_to_wiki();
        }
    }

    fn draw_book_actions(&mut self, ui: &mut egui::Ui) {
        if ui.button(self.catalog.tr("ui.action.run_ocr")).clicked() {
            self.spawn_ocr_active_page();
        }
        if ui
            .button(self.catalog.tr("ui.action.split_spread"))
            .clicked()
        {
            self.split_active_spread(ui.ctx());
        }
        if ui
            .button(self.catalog.tr("ui.action.clean_shadow"))
            .clicked()
        {
            self.edit_active_image(ui.ctx(), |path| Command::ImageCleanShadow {
                path,
                radius: 12,
            });
        }
        self.draw_rotate(ui);
        if ui
            .button(self.catalog.tr("ui.action.save_corpus"))
            .clicked()
        {
            self.save_active_to_depot();
        }
        ui.menu_button(self.catalog.tr("menu.export").to_string(), |ui| {
            if ui
                .button(self.catalog.tr("ui.action.export_epub"))
                .clicked()
            {
                self.export_book_epub();
                ui.close();
            }
            self.draw_multi_pdf(ui);
        });
    }

    fn draw_photo_actions(&mut self, ui: &mut egui::Ui) {
        if self.photo.busy {
            ui.disable();
        }
        match self.photo_kind {
            PhotoKind::Prints => {
                if ui.button(self.catalog.tr("ui.action.split_bed")).clicked() {
                    self.split_active_bed(ui.ctx());
                }
            }
            PhotoKind::Film => {
                for (key, color_mode) in [
                    ("ui.action.invert_negative", "c41"),
                    ("ui.action.invert_bw", "bw"),
                ] {
                    if ui.button(self.catalog.tr(key)).clicked() {
                        self.add_photo_version(|path| invert(path, color_mode));
                    }
                }
                if ui.button(self.catalog.tr("ui.action.ir_clean")).clicked() {
                    if let Some(ir) = rfd::FileDialog::new()
                        .add_filter(
                            "IR Scan Image",
                            &["png", "tif", "tiff", "bmp", "jpg", "jpeg"],
                        )
                        .pick_file()
                    {
                        self.add_photo_version(|path| Command::PhotoIrClean {
                            path,
                            ir_path: Some(ir.to_string_lossy().into_owned()),
                            strength: "medium".to_string(),
                            alpha_is_ir: false,
                        });
                    }
                }
                if ui
                    .button(self.catalog.tr("ui.action.reduce_grain"))
                    .clicked()
                {
                    self.add_photo_version(reduce_grain);
                }
            }
        }
        if ui
            .button(self.catalog.tr("ui.action.restore_fading"))
            .clicked()
        {
            self.add_photo_version(restore_fading);
        }
        if ui.button(self.catalog.tr("ui.action.despeckle")).clicked() {
            self.add_photo_version(despeckle);
        }
        self.draw_rotate(ui);
        ui.separator();
        if ui
            .button(self.catalog.tr("ui.action.send_photocraft"))
            .clicked()
        {
            self.send_active_photo("PhotoCraft", |path, label| Command::PhotoCraftSend {
                path,
                label,
                dpi: None,
                film_mode: None,
            });
        }
        if ui
            .button(self.catalog.tr("ui.action.send_lightcraft"))
            .clicked()
        {
            self.send_active_photo("LightCraft", |path, label| Command::LightCraftSend {
                path,
                label,
                dpi: None,
                film_mode: None,
            });
        }
    }

    fn draw_rotate(&mut self, ui: &mut egui::Ui) {
        if ui.button(self.catalog.tr("ui.action.rotate")).clicked() {
            self.edit_active_image(ui.ctx(), |path| Command::ImageRotate { path, degrees: 90 });
        }
    }

    fn draw_multi_pdf(&mut self, ui: &mut egui::Ui) {
        if ui
            .button(self.catalog.tr("ui.action.export_multi_pdf"))
            .clicked()
        {
            self.export_searchable_pdf(true);
            ui.close();
        }
    }

    /// The scan with its text beside it, or the photo.
    fn draw_preview(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if self.desk.reads_text() {
            return self.draw_text_check(ui, palette);
        }
        let Some(page) = self.pile().active() else {
            return;
        };
        if let (Some(before), Some(after)) = (page.before.clone(), page.texture.clone()) {
            let labels = ["ui.photo.before", "ui.photo.after"].map(|k| self.catalog.tr(k));
            draw_compare(ui, &before, &after, &mut self.photo.split, labels);
        } else if let Some(tex) = &page.texture {
            let room = photo_room(ui);
            ui.add(egui::Image::new(tex).max_size(room).shrink_to_fit());
        }
    }

    /// Let the user choose images or PDFs for the current scan page.
    pub(crate) fn pick_files(&mut self, ctx: &egui::Context) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Documents & Images",
                &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "pdf"],
            )
            .pick_files()
        {
            self.show_desk(self.desk);
            for path in files {
                self.add_page_from_path(ctx, self.desk, path);
            }
        }
    }

    fn run_hot_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let inbox = folder.to_string_lossy().into_owned();
        let engine = self.selected_engine.clone();
        let language = self.ocr_language();
        self.busy_label = Some("Running Hot Folder batch...".to_string());
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.dispatch(Command::BatchProcessFolder {
                    inbox_dir: inbox,
                    output_dir: None,
                    engine,
                    language,
                    create_searchable_pdf: true,
                    organize: true,
                    move_processed: true,
                })
                .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::BatchDone(res));
        });
    }

    fn active_path(&self) -> Option<String> {
        self.pile().active().map(PageCard::path_or_label)
    }

    /// Run a rotate or shadow command and show its result in place of the old image.
    pub(crate) fn edit_active_image(
        &mut self,
        ctx: &egui::Context,
        make: impl FnOnce(String) -> Command,
    ) {
        let Some(path) = self.active_path() else {
            return;
        };
        let output = match self.engine.dispatch(make(path)) {
            Ok(CommandResult::Rotate(rep)) => rep.output_path,
            Ok(CommandResult::CleanShadow(rep)) => rep.output_path,
            Ok(_) => return,
            Err(err) => return self.push_log("ERR", err.to_string()),
        };
        let file = PathBuf::from(&output);
        if let Some(page) = self.pile_mut().active_mut() {
            page.texture = Self::load_texture(ctx, &file, page.id);
            page.file_path = Some(file);
            page.before = None;
            page.checked = Default::default();
        }
        self.push_log("INFO", format!("Saved -> {output}"));
    }

    fn split_active_bed(&mut self, ctx: &egui::Context) {
        let Some(path) = self.active_path() else {
            return;
        };
        match self.engine.dispatch(Command::PhotoSplitBed {
            path,
            min_area_ratio: 0.03,
            bg_tolerance: 24,
        }) {
            Ok(CommandResult::BedSplit(rep)) => {
                for crop in &rep.crops {
                    self.add_page_from_path(ctx, self.desk, PathBuf::from(&crop.output_path));
                }
                self.push_log("INFO", format!("Found {} photo(s)", rep.crops.len()));
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err.to_string()),
        }
    }

    fn split_active_spread(&mut self, ctx: &egui::Context) {
        let Some(path) = self.active_path() else {
            return;
        };
        match self.split_spread_paths(&path) {
            Ok(halves) => {
                let cards = halves
                    .into_iter()
                    .map(|p| self.new_card(ctx, p))
                    .collect::<Vec<_>>();
                let first_new_id = cards.first().map_or(u64::MAX, |c| c.id);
                self.pile_mut().replace_active(cards);
                self.push_log("INFO", "Spread split into two pages");
                // The old text belonged to the double page, so read the halves again.
                if self.prefs.auto_ocr_after_scan {
                    self.spawn_ocr(self.desk, |p| p.id >= first_new_id);
                }
            }
            Err(err) => self.push_log("ERR", err),
        }
    }

    /// Split a double page; the two halves come back in reading order.
    pub(crate) fn split_spread_paths(&mut self, path: &str) -> Result<[PathBuf; 2], String> {
        match self.engine.dispatch(Command::ImageSplitSpread {
            path: path.to_string(),
            gutter_search_ratio: 0.2,
            trim_margin_px: 4,
        }) {
            Ok(CommandResult::SplitSpread(rep)) => {
                let (left, right) = (rep.left_path.into(), rep.right_path.into());
                Ok(if self.prefs.book_rtl_order {
                    [right, left]
                } else {
                    [left, right]
                })
            }
            Ok(_) => Err("unexpected split result".to_string()),
            Err(err) => Err(err.to_string()),
        }
    }

    fn save_active_to_depot(&mut self) {
        let Some(page) = self.pile().active() else {
            return;
        };
        let mut tags =
            ocrcraft_core::organizer::classify_document(&page.label, &page.ocr_text).suggested_tags;
        tags.push("desktop".to_string());
        let command = Command::CorpusRegister {
            title: page.label.clone(),
            source_path: page.path_or_label(),
            ocr_text: page.ocr_text.clone(),
            engine: page
                .ocr_engine
                .clone()
                .unwrap_or_else(|| self.selected_engine.clone()),
            tags,
        };
        match self.engine.dispatch(command) {
            Ok(CommandResult::CorpusItem(doc)) => {
                self.corpus_changed();
                self.push_log("INFO", format!("Saved to Corpus Depot ({})", doc.id));
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err.to_string()),
        }
    }

    fn organize_active(&mut self) {
        let Some(page) = self.pile().active() else {
            return;
        };
        let command = Command::OrganizeFile {
            title: page.label.clone(),
            text: page.ocr_text.clone(),
            source_path: Some(page.path_or_label()),
            archive_root: None,
        };
        match self.engine.dispatch(command) {
            Ok(CommandResult::Organized(rep)) => {
                self.push_log(
                    "INFO",
                    format!("Filed [{}] -> {}", rep.category, rep.markdown_path),
                );
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err.to_string()),
        }
    }

    fn publish_active_to_wiki(&mut self) {
        let Some(page) = self.pile().active() else {
            return;
        };
        let command = Command::WikiCraftPublish {
            title: page.label.clone(),
            ocr_text: page.ocr_text.clone(),
            slug: None,
            source_path: Some(page.path_or_label()),
            tags: Vec::new(),
        };
        match self.engine.dispatch(command) {
            Ok(CommandResult::WikiPublish(rep)) => {
                self.push_log(
                    "INFO",
                    format!(
                        "WikiCraft [{}] ({}) -> {}",
                        rep.slug, rep.delivered_via, rep.export_path
                    ),
                );
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err.to_string()),
        }
    }

    fn send_active_photo(
        &mut self,
        app: &str,
        make: impl FnOnce(String, Option<String>) -> Command,
    ) {
        let Some(page) = self.pile().active() else {
            return;
        };
        let command = make(page.path_or_label(), Some(page.label.clone()));
        match self.engine.dispatch(command) {
            Ok(CommandResult::PhotoCraftHandoff(rep)) => {
                let image = &rep.staged_image_path;
                let msg = if rep.delivered_via.ends_with("-app") {
                    format!("Launched {app} with {image}")
                } else {
                    format!("{app} not installed; staged in handoff folder: {image}")
                };
                self.push_log("INFO", msg);
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err.to_string()),
        }
    }

    /// Ask for a file name, then export the active page. The dialog asks before overwriting.
    fn export_active(
        &mut self,
        filter: &str,
        suffix: &str,
        make: impl FnOnce(&PageCard, String) -> Command,
    ) {
        let Some(page) = self.pile().active() else {
            return;
        };
        let ext = suffix.rsplit('.').next().unwrap_or(suffix);
        let Some(chosen) = rfd::FileDialog::new()
            .add_filter(filter, &[ext])
            .set_file_name(format!("{}.{suffix}", page.label))
            .save_file()
        else {
            return;
        };
        let command = make(page, chosen.to_string_lossy().into_owned());
        self.run_export(command);
    }

    fn export_book_epub(&mut self) {
        let chosen_pages = self.pile().selected_or_all();
        let Some(first) = chosen_pages.first() else {
            return;
        };
        let title = first.label.clone();
        let chapters = chosen_pages
            .iter()
            .enumerate()
            .map(|(i, p)| EpubChapter {
                title: format!("Page {} - {}", i + 1, p.label),
                text: p.ocr_text.clone(),
            })
            .collect();
        let Some(chosen) = rfd::FileDialog::new()
            .add_filter("EPUB", &["epub"])
            .set_file_name("book.epub")
            .save_file()
        else {
            return;
        };
        self.run_export(Command::ExportEpub {
            title,
            author: "OCRCraft".to_string(),
            chapters,
            output_path: chosen.to_string_lossy().into_owned(),
            overwrite: true,
        });
    }

    fn run_export(&mut self, command: Command) {
        match self.engine.dispatch(command) {
            Ok(CommandResult::Export(rep)) => {
                self.push_log("INFO", format!("Exported -> {}", rep.output_path));
            }
            Ok(CommandResult::SearchablePdf(rep)) => {
                self.push_log("INFO", format!("Exported -> {}", rep.output_path));
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err.to_string()),
        }
    }
}
