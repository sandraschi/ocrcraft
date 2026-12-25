//! In-app Craft Help Center modal with tabbed topics, searchable 39-command reference,
//! keyboard shortcuts, and About / StoryTold independence notice -- 100% localized via i18n.

use eframe::egui::{self, CornerRadius, Margin, Stroke, Vec2};
use ocrcraft_core::command_catalog;

use crate::i18n::Catalog;
use crate::theme::{skin_card, SkinPalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelpTab {
    #[default]
    Quickstart,
    BookAndDuplex,
    PhotoAndFilm,
    Shortcuts,
    Commands,
    About,
}

#[derive(Debug, Default)]
pub struct HelpState {
    pub open: bool,
    pub tab: HelpTab,
    pub cmd_filter: String,
}

impl HelpState {
    pub fn open_tab(&mut self, tab: HelpTab) {
        self.tab = tab;
        self.open = true;
    }

    pub fn draw(&mut self, ctx: &egui::Context, palette: &SkinPalette, catalog: &Catalog) {
        if !self.open {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.open = false;
            return;
        }

        let mut still_open = self.open;
        egui::Window::new(catalog.tr("ui.help.title"))
            .id(egui::Id::unique("ocrcraft_help_center"))
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(820.0, 540.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::new()
                    .corner_radius(CornerRadius::same(10))
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.2, palette.card_border))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Left topic rail
                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .stroke(Stroke::new(1.0, palette.card_border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_min_width(175.0);
                            ui.set_min_height(460.0);
                            ui.vertical(|ui| {
                                for (tab, key) in [
                                    (HelpTab::Quickstart, "ui.help.tab.quickstart"),
                                    (HelpTab::BookAndDuplex, "ui.help.tab.book"),
                                    (HelpTab::PhotoAndFilm, "ui.help.tab.photo"),
                                    (HelpTab::Shortcuts, "ui.help.tab.shortcuts"),
                                    (HelpTab::Commands, "ui.help.tab.commands"),
                                    (HelpTab::About, "ui.help.tab.about"),
                                ] {
                                    let active = self.tab == tab;
                                    let resp = ui.selectable_label(
                                        active,
                                        egui::RichText::new(catalog.tr(key)).size(13.5),
                                    );
                                    if resp.clicked() {
                                        self.tab = tab;
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        });

                    ui.add_space(12.0);

                    // Right content area
                    egui::ScrollArea::vertical()
                        .id_salt("help_center_body")
                        .show(ui, |ui| {
                            ui.set_min_width(575.0);
                            match self.tab {
                                HelpTab::Quickstart => draw_quickstart(ui, palette, catalog),
                                HelpTab::BookAndDuplex => draw_book_help(ui, palette, catalog),
                                HelpTab::PhotoAndFilm => draw_photo_help(ui, palette, catalog),
                                HelpTab::Shortcuts => draw_shortcuts(ui, palette, catalog),
                                HelpTab::Commands => {
                                    draw_commands(ui, palette, catalog, &mut self.cmd_filter)
                                }
                                HelpTab::About => draw_about(ui, palette, catalog),
                            }
                        });
                });
            });
        self.open = still_open;
    }
}

fn draw_quickstart(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.qs.heading"))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.qs.s1_title"))
                .strong()
                .color(palette.accent_ok),
        );
        ui.label(catalog.tr("ui.help.qs.s1_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.qs.s2_title"))
                .strong()
                .color(palette.accent_a),
        );
        ui.label(catalog.tr("ui.help.qs.s2_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.qs.s3_title"))
                .strong()
                .color(palette.accent_b),
        );
        ui.label(catalog.tr("ui.help.qs.s3_body"));
    });
}

fn draw_book_help(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.book.heading"))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.book.s1_title"))
                .strong()
                .color(palette.accent_a),
        );
        ui.label(catalog.tr("ui.help.book.s1_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.book.s2_title"))
                .strong()
                .color(palette.accent_ok),
        );
        ui.label(catalog.tr("ui.help.book.s2_body"));
    });
}

fn draw_photo_help(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.photo.heading"))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.photo.s1_title"))
                .strong()
                .color(palette.accent_a),
        );
        ui.label(catalog.tr("ui.help.photo.s1_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.photo.s2_title"))
                .strong()
                .color(palette.accent_b),
        );
        ui.label(catalog.tr("ui.help.photo.s2_body"));
    });
}

fn draw_shortcuts(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.keys.heading"))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        egui::Grid::new("help_shortcuts_grid")
            .num_columns(2)
            .spacing(Vec2::new(24.0, 8.0))
            .striped(true)
            .show(ui, |ui| {
                for (keys, key_id) in [
                    ("F1", "ui.help.keys.f1"),
                    ("Ctrl + O", "ui.help.keys.open"),
                    ("Ctrl + Shift + S", "ui.help.keys.scan"),
                    ("Ctrl + B", "ui.help.keys.nav"),
                    ("Ctrl + J", "ui.help.keys.chat"),
                    ("Ctrl + Shift + T", "ui.help.keys.theme"),
                    ("Escape", "ui.help.keys.esc"),
                ] {
                    ui.label(
                        egui::RichText::new(keys)
                            .monospace()
                            .strong()
                            .color(palette.accent_a),
                    );
                    ui.label(catalog.tr(key_id));
                    ui.end_row();
                }
            });
    });
}

fn draw_commands(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog, filter: &mut String) {
    let cat = command_catalog();
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.cmds.heading"))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(catalog.tr("ui.help.cmds.filter"));
        ui.text_edit_singleline(filter);
    });
    ui.add_space(8.0);

    let q = filter.trim().to_ascii_lowercase();
    skin_card(ui, palette, |ui| {
        egui::Grid::new("help_commands_grid")
            .num_columns(2)
            .spacing(Vec2::new(16.0, 6.0))
            .striped(true)
            .show(ui, |ui| {
                for spec in &cat {
                    let localized_desc = catalog.tr(&spec.id);
                    if !q.is_empty()
                        && !spec.id.to_ascii_lowercase().contains(&q)
                        && !localized_desc.to_ascii_lowercase().contains(&q)
                    {
                        continue;
                    }
                    ui.label(
                        egui::RichText::new(&spec.id)
                            .monospace()
                            .strong()
                            .color(palette.accent_a),
                    );
                    ui.label(localized_desc);
                    ui.end_row();
                }
            });
    });
}

fn draw_about(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(format!("OCRCraft v{}", env!("CARGO_PKG_VERSION")))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(catalog.tr("ui.help.about.desc"));
        ui.add_space(8.0);
        ui.label(catalog.tr("ui.help.about.arch"));
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.about.notice")).color(palette.text_secondary),
        );
    });
}
