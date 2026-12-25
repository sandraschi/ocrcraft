//! In-app Craft Help Center modal with tabbed topics, searchable 39-command reference,
//! keyboard shortcuts, and About / StoryTold independence notice -- 100% localized via i18n.

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Vec2};
use ocrcraft_core::command_catalog;

use crate::i18n::Catalog;
use crate::theme::{skin_card, SkinPalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelpTab {
    #[default]
    Quickstart,
    BookAndDuplex,
    PhotoAndFilm,
    SlideScanning,
    SlideScanners,
    Shortcuts,
    Commands,
    About,
}

const GUIDE_URL: &str = "https://github.com/sandraschi/ocrcraft/blob/main/docs/help/";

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

        // Softly dimmed backdrop so the Help Center stands out cleanly above workspace panels
        let screen = ctx.content_rect();
        let dim = if palette.is_light { 90 } else { 150 };
        egui::Area::new(egui::Id::unique("ocrcraft_help_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_black_alpha(dim));
            });

        let mut close_clicked = false;
        egui::Window::new(catalog.tr("ui.help.title"))
            .id(egui::Id::unique("ocrcraft_help_center"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .fixed_size(Vec2::new(840.0, 560.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::new()
                    .corner_radius(CornerRadius::same(12))
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.2, palette.card_border))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                // Header row with title + Close button
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(catalog.tr("ui.help.title"))
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(catalog.tr("ui.action.close")).clicked() {
                            close_clicked = true;
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(10.0);

                // Top-aligned two-column layout: fixed left topic rail + bounded scrollable body
                ui.horizontal_top(|ui| {
                    egui::Frame::new()
                        .fill(palette.chassis)
                        .stroke(Stroke::new(1.0, palette.card_border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(172.0);
                            ui.set_min_height(455.0);
                            ui.vertical(|ui| {
                                for (tab, key) in [
                                    (HelpTab::Quickstart, "ui.help.tab.quickstart"),
                                    (HelpTab::BookAndDuplex, "ui.help.tab.book"),
                                    (HelpTab::PhotoAndFilm, "ui.help.tab.photo"),
                                    (HelpTab::SlideScanning, "ui.help.tab.slides"),
                                    (HelpTab::SlideScanners, "ui.help.tab.scanners"),
                                    (HelpTab::Shortcuts, "ui.help.tab.shortcuts"),
                                    (HelpTab::Commands, "ui.help.tab.commands"),
                                    (HelpTab::About, "ui.help.tab.about"),
                                ] {
                                    let active = self.tab == tab;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(catalog.tr(key))
                                            .size(13.0)
                                            .strong()
                                            .color(if active {
                                                if palette.is_light {
                                                    Color32::WHITE
                                                } else {
                                                    palette.text_primary
                                                }
                                            } else {
                                                palette.text_secondary
                                            }),
                                    )
                                    .min_size(Vec2::new(160.0, 28.0))
                                    .fill(if active {
                                        palette.accent_a
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .corner_radius(CornerRadius::same(6));
                                    if ui.add(btn).clicked() {
                                        self.tab = tab;
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        });

                    ui.add_space(14.0);

                    egui::ScrollArea::vertical()
                        .id_salt("help_center_body")
                        .max_height(465.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(580.0);
                            ui.vertical(|ui| match self.tab {
                                HelpTab::Quickstart => draw_quickstart(ui, palette, catalog),
                                HelpTab::BookAndDuplex => draw_book_help(ui, palette, catalog),
                                HelpTab::PhotoAndFilm => draw_photo_help(ui, palette, catalog),
                                HelpTab::SlideScanning => draw_guide(
                                    ui,
                                    palette,
                                    catalog,
                                    "slides",
                                    &["slide-scanning.md"],
                                ),
                                HelpTab::SlideScanners => draw_guide(
                                    ui,
                                    palette,
                                    catalog,
                                    "scanners",
                                    &["slide-scanners.md", "opticfilm.md"],
                                ),
                                HelpTab::Shortcuts => draw_shortcuts(ui, palette, catalog),
                                HelpTab::Commands => {
                                    draw_commands(ui, palette, catalog, &mut self.cmd_filter)
                                }
                                HelpTab::About => draw_about(ui, palette, catalog),
                            });
                        });
                });
            });

        if close_clicked {
            self.open = false;
        }
    }
}

fn draw_quickstart(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.qs.heading"))
            .size(17.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.qs.s1_title"))
                .strong()
                .color(palette.accent_ok),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.qs.s1_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.qs.s2_title"))
                .strong()
                .color(palette.accent_a),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.qs.s2_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.qs.s3_title"))
                .strong()
                .color(palette.accent_b),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.qs.s3_body"));
    });
}

fn draw_book_help(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.book.heading"))
            .size(17.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.book.s1_title"))
                .strong()
                .color(palette.accent_a),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.book.s1_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.book.s2_title"))
                .strong()
                .color(palette.accent_ok),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.book.s2_body"));
    });
}

fn draw_photo_help(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.photo.heading"))
            .size(17.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.photo.s1_title"))
                .strong()
                .color(palette.accent_a),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.photo.s1_body"));
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.photo.s2_title"))
                .strong()
                .color(palette.accent_b),
        );
        ui.add_space(4.0);
        ui.label(catalog.tr("ui.help.photo.s2_body"));
    });
}

/// A help topic of three cards, followed by links to the full guides online.
fn draw_guide(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    catalog: &Catalog,
    topic: &str,
    guides: &[&str],
) {
    ui.label(
        egui::RichText::new(catalog.tr(&format!("ui.help.tab.{topic}")))
            .size(17.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    for (card, color) in [
        ("s1", palette.accent_ok),
        ("s2", palette.accent_a),
        ("s3", palette.accent_b),
    ] {
        skin_card(ui, palette, |ui| {
            ui.set_width(540.0);
            ui.label(
                egui::RichText::new(catalog.tr(&format!("ui.help.{topic}.{card}_title")))
                    .strong()
                    .color(color),
            );
            ui.add_space(4.0);
            ui.label(catalog.tr(&format!("ui.help.{topic}.{card}_body")));
        });
        ui.add_space(8.0);
    }
    for guide in guides {
        ui.hyperlink_to(*guide, format!("{GUIDE_URL}{guide}"));
    }
}

fn draw_shortcuts(ui: &mut egui::Ui, palette: &SkinPalette, catalog: &Catalog) {
    ui.label(
        egui::RichText::new(catalog.tr("ui.help.keys.heading"))
            .size(17.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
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
            .size(17.0)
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
        ui.set_width(540.0);
        egui::Grid::new("help_commands_grid")
            .num_columns(2)
            .max_col_width(340.0)
            .spacing(Vec2::new(14.0, 6.0))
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
            .size(17.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.set_width(540.0);
        ui.label(catalog.tr("ui.help.about.desc"));
        ui.add_space(8.0);
        ui.label(catalog.tr("ui.help.about.arch"));
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(catalog.tr("ui.help.about.notice")).color(palette.text_secondary),
        );
    });
}
