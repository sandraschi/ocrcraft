use std::path::PathBuf;

use craft_biz_ui::i18n::locale_selector;
use eframe::egui;
use ocrcraft_core::{Command, CommandResult};

use crate::corpus_ui::CorpusAction;
use crate::i18n::Locale;
use crate::scan_desk::ScanDesk;
use crate::scan_ui;
use crate::theme::{
    error_color, name_control, paint_backdrop, skin_card, skin_settings_card, NavLayout,
    SkinPalette,
};
use crate::{open_in_explorer, ActiveView, OcrCraftApp};

impl OcrCraftApp {
    pub(crate) fn render_central_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        palette: &SkinPalette,
    ) {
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
                    palette,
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
                        ActiveView::Scan(_) => self.draw_scan_desk(ui, palette),
                        ActiveView::PdfStudio => self.draw_pdf_studio(ui, palette),
                        ActiveView::Compare => {
                            skin_card(ui, palette, |ui| {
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
                            let act = self.corpus_ui.draw(ui, palette, &self.catalog);
                            match act {
                                CorpusAction::None => {}
                                CorpusAction::Refresh => self.refresh_corpus(),
                                CorpusAction::OpenInWorkspace(doc) => {
                                    let title = doc.title.clone();
                                    self.open_from_depot(ctx, doc);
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
                                    self.open_from_depot(ctx, doc);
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
                            skin_card(ui, palette, |ui| {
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
                            skin_card(ui, palette, |ui| {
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
                                                "ERR" => error_color(palette),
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
                                    skin_card(ui, palette, |ui| {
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

                                    skin_card(ui, palette, |ui| {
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
