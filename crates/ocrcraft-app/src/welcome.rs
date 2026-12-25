//! DevCraft-inspired "3-3-1" Welcome Screen for OCRCraft:
//! 1-line identity + custom vector optical scanner emblem,
//! 3 equal-height 1-click starter cards with top accent rules,
//! 3 live readiness pills, shortcut hints, and startup preference footer.

use eframe::egui::{self, Color32, CornerRadius, Margin, Pos2, Rect, Stroke, Vec2};

use crate::i18n::Catalog;
use crate::theme::{accent_button, pill_badge, SkinPalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeAction {
    None,
    ScanNow,
    OpenFile,
    OpenHelp,
    EnterWorkspace,
}

#[derive(Debug, Clone, Copy)]
pub struct WelcomeReadiness {
    pub available_engines: usize,
    pub scanner_count: usize,
    pub corpus_count: usize,
    pub probe_done: bool,
}

pub fn draw_welcome_screen(
    ctx: &egui::Context,
    palette: &SkinPalette,
    catalog: &Catalog,
    ready: &WelcomeReadiness,
    show_on_startup: &mut bool,
    startup_changed: &mut bool,
) -> WelcomeAction {
    let mut action = WelcomeAction::None;

    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        return WelcomeAction::EnterWorkspace;
    }

    // Softly dimmed full-screen backdrop
    let screen = ctx.content_rect();
    let dim = if palette.is_light { 105 } else { 175 };
    egui::Area::new(egui::Id::unique("ocrcraft_welcome_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(dim));
        });

    egui::Window::new("Welcome to OCRCraft")
        .id(egui::Id::unique("ocrcraft_welcome_modal"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(780.0, 490.0))
        .frame(
            egui::Frame::new()
                .corner_radius(CornerRadius::same(12))
                .fill(palette.canvas)
                .stroke(Stroke::new(1.2, palette.card_border))
                .inner_margin(Margin::same(28)),
        )
        .show(ctx, |ui| {
            // 1. Hero Header with custom vector OCRCraft optical-scan emblem
            ui.horizontal(|ui| {
                draw_ocrcraft_emblem(ui, palette, Vec2::new(64.0, 64.0));
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("OCRCraft  v{}", env!("CARGO_PKG_VERSION")))
                            .size(24.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(catalog.tr("ui.welcome.subtitle"))
                            .size(14.0)
                            .color(palette.text_secondary),
                    );
                });
            });

            ui.add_space(18.0);
            ui.separator();
            ui.add_space(16.0);

            // 2. Three equal-height 1-click visual Starter Cards
            ui.columns(3, |cols| {
                if starter_card(
                    &mut cols[0],
                    palette,
                    catalog.tr("ui.welcome.card1.title"),
                    catalog.tr("ui.welcome.card1.desc"),
                    catalog.tr("ui.welcome.card1.btn"),
                    palette.accent_ok,
                ) {
                    action = WelcomeAction::ScanNow;
                }
                if starter_card(
                    &mut cols[1],
                    palette,
                    catalog.tr("ui.welcome.card2.title"),
                    catalog.tr("ui.welcome.card2.desc"),
                    catalog.tr("ui.welcome.card2.btn"),
                    palette.accent_a,
                ) {
                    action = WelcomeAction::OpenFile;
                }
                if starter_card(
                    &mut cols[2],
                    palette,
                    catalog.tr("ui.welcome.card3.title"),
                    catalog.tr("ui.welcome.card3.desc"),
                    catalog.tr("ui.welcome.card3.btn"),
                    palette.accent_b,
                ) {
                    action = WelcomeAction::OpenHelp;
                }
            });

            ui.add_space(18.0);

            // 3. Three live Readiness Pills + Shortcut strip
            ui.horizontal_wrapped(|ui| {
                let eng_txt = format!(
                    "{}: {}",
                    catalog.tr("ui.status.engines"),
                    ready.available_engines
                );
                let eng_col = if ready.available_engines > 0 {
                    palette.accent_ok
                } else {
                    palette.accent_warn
                };
                pill_badge(ui, palette, &eng_txt, eng_col);

                let scan_txt = if !ready.probe_done {
                    format!("{}: ...", catalog.tr("ui.status.scanner"))
                } else if ready.scanner_count > 0 {
                    format!(
                        "{}: {}",
                        catalog.tr("ui.status.scanner"),
                        ready.scanner_count
                    )
                } else {
                    format!("{}: 0", catalog.tr("ui.status.scanner"))
                };
                let scan_col = if ready.scanner_count > 0 {
                    palette.accent_ok
                } else {
                    palette.accent_warn
                };
                pill_badge(ui, palette, &scan_txt, scan_col);

                let corp_txt =
                    format!("{}: {}", catalog.tr("ui.status.corpus"), ready.corpus_count);
                pill_badge(ui, palette, &corp_txt, palette.accent_a);
            });

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(catalog.tr("ui.welcome.shortcuts_hint"))
                    .size(12.0)
                    .color(palette.text_secondary),
            );

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(12.0);

            // 4. Footer: Startup Preference + Help + Enter Workspace
            ui.horizontal(|ui| {
                if ui
                    .checkbox(show_on_startup, catalog.tr("ui.welcome.show_on_startup"))
                    .changed()
                {
                    *startup_changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, palette, catalog.tr("ui.welcome.enter")).clicked() {
                        action = WelcomeAction::EnterWorkspace;
                    }
                    if ui.button(catalog.tr("menu.help")).clicked() {
                        action = WelcomeAction::OpenHelp;
                    }
                });
            });
        });

    action
}

fn starter_card(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    title: &str,
    desc: &str,
    btn_label: &str,
    accent: Color32,
) -> bool {
    let mut clicked = false;
    egui::Frame::new()
        .fill(palette.card_fill)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_min_width(width);
                ui.set_min_height(176.0);
                let (bar, _) = ui.allocate_exact_size(Vec2::new(38.0, 3.5), egui::Sense::hover());
                ui.painter().rect_filled(bar, 1.5, accent);
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(title)
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(desc)
                        .size(12.5)
                        .color(palette.text_secondary),
                );
                ui.add_space(14.0);
                if ui.button(egui::RichText::new(btn_label).strong()).clicked() {
                    clicked = true;
                }
            });
        });
    clicked
}

pub fn draw_ocrcraft_emblem(ui: &mut egui::Ui, palette: &SkinPalette, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, 12.0, palette.card_fill);
    p.rect_stroke(
        rect,
        12.0,
        Stroke::new(1.5, palette.accent_a),
        egui::StrokeKind::Inside,
    );

    // Stylized document page inside optical viewfinder corners
    let pad = rect.width() * 0.22;
    let page = Rect::from_min_max(
        Pos2::new(rect.left() + pad, rect.top() + pad * 0.85),
        Pos2::new(rect.right() - pad, rect.bottom() - pad * 0.85),
    );
    p.rect_stroke(
        page,
        3.0,
        Stroke::new(1.3, palette.text_secondary),
        egui::StrokeKind::Inside,
    );

    // Extracted text lines inside the page
    let lx0 = page.left() + 5.0;
    let lx1 = page.right() - 5.0;
    let ly_top = page.top() + 8.0;
    let step = (page.height() - 16.0) / 3.0;
    for i in 0..4 {
        let y = ly_top + step * (i as f32);
        let right = if i == 3 {
            lx0 + (lx1 - lx0) * 0.62
        } else {
            lx1
        };
        p.line_segment(
            [Pos2::new(lx0, y), Pos2::new(right, y)],
            Stroke::new(1.8, palette.text_primary),
        );
    }

    // Glowing cyan/emerald horizontal optical scan laser beam across the page
    let scan_y = rect.center().y + 2.0;
    p.line_segment(
        [
            Pos2::new(rect.left() + 8.0, scan_y),
            Pos2::new(rect.right() - 8.0, scan_y),
        ],
        Stroke::new(2.4, palette.accent_ok),
    );
    p.circle_filled(
        Pos2::new(rect.right() - 10.0, scan_y),
        3.0,
        palette.accent_ok,
    );

    // Four optical registration bracket corners
    let c_len = 8.0;
    let inset = 6.0;
    let b_stroke = Stroke::new(1.6, palette.accent_b);
    let corners = [
        (
            Pos2::new(rect.left() + inset, rect.top() + inset),
            Vec2::new(c_len, 0.0),
            Vec2::new(0.0, c_len),
        ),
        (
            Pos2::new(rect.right() - inset, rect.top() + inset),
            Vec2::new(-c_len, 0.0),
            Vec2::new(0.0, c_len),
        ),
        (
            Pos2::new(rect.left() + inset, rect.bottom() - inset),
            Vec2::new(c_len, 0.0),
            Vec2::new(0.0, -c_len),
        ),
        (
            Pos2::new(rect.right() - inset, rect.bottom() - inset),
            Vec2::new(-c_len, 0.0),
            Vec2::new(0.0, -c_len),
        ),
    ];
    for (pt, dx, dy) in corners {
        p.line_segment([pt, pt + dx], b_stroke);
        p.line_segment([pt, pt + dy], b_stroke);
    }
}
