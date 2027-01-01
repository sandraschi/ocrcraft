use craft_biz_ui::i18n::locale_selector;
use eframe::egui;
use ocrcraft_core::Command;

use crate::help::HelpTab;
use crate::i18n::Locale;
use crate::scan_desk::{PhotoKind, ScanDesk};
use crate::theme::{skin_toolbar_controls, status_led, NavLayout, SkinId};
use crate::welcome::{draw_ocrcraft_emblem, draw_welcome_screen, WelcomeAction, WelcomeReadiness};
use crate::{open_worker_engine, ActiveView, BgResult, OcrCraftApp, NAV_ITEMS};

impl OcrCraftApp {
    pub(crate) fn handle_zoom(ctx: &egui::Context) {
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

    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn render_menu_bar(&mut self, ui: &mut egui::Ui) {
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

    pub(crate) fn render_nav(&mut self, ui: &mut egui::Ui) {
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

    pub(crate) fn scan_command(&self) -> Command {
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
    pub(crate) fn trigger_hardware_scan(&mut self) {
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

    pub(crate) fn trigger_photocopy(&mut self) {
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

    pub(crate) fn render_page_rail(&mut self, ui: &mut egui::Ui) {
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

    pub(crate) fn render_welcome(&mut self, ctx: &egui::Context) {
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
