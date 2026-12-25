use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NavLayout {
    #[default]
    Sidebar,
    Topbar,
}

impl NavLayout {
    pub fn toggle(self) -> Self {
        match self {
            Self::Sidebar => Self::Topbar,
            Self::Topbar => Self::Sidebar,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sidebar => "Sidebar",
            Self::Topbar => "Topbar",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SkinPalette {
    pub is_light: bool,
    pub canvas: Color32,
    pub sidebar_bg: Color32,
    pub card_fill: Color32,
    pub card_border: Color32,
    pub widget_bg: Color32,
    pub widget_hover: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent_a: Color32,
    pub accent_b: Color32,
    pub accent_ok: Color32,
    pub accent_warn: Color32,
    pub accent_err: Color32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeId {
    #[default]
    MidnightBlue,
    ObsidianSlate,
    ForestPine,
    PaperLight,
    WarmIvory,
    HighContrast,
}

impl ThemeId {
    pub const ALL: [Self; 6] = [
        Self::MidnightBlue,
        Self::ObsidianSlate,
        Self::ForestPine,
        Self::PaperLight,
        Self::WarmIvory,
        Self::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MidnightBlue => "Midnight Blue (Dark)",
            Self::ObsidianSlate => "Obsidian Slate (Dark)",
            Self::ForestPine => "Forest Pine (Dark)",
            Self::PaperLight => "Paper Light",
            Self::WarmIvory => "Warm Ivory (Light)",
            Self::HighContrast => "High Contrast",
        }
    }

    pub fn is_dark(self) -> bool {
        !self.palette().is_light
    }

    pub fn toggle_light_dark(self) -> Self {
        if self.is_dark() {
            Self::PaperLight
        } else {
            Self::MidnightBlue
        }
    }

    pub fn palette(self) -> SkinPalette {
        match self {
            Self::MidnightBlue => SkinPalette {
                is_light: false,
                canvas: Color32::from_rgb(13, 18, 30),
                sidebar_bg: Color32::from_rgb(10, 14, 24),
                card_fill: Color32::from_rgb(20, 27, 44),
                card_border: Color32::from_rgb(42, 56, 86),
                widget_bg: Color32::from_rgb(27, 36, 58),
                widget_hover: Color32::from_rgb(38, 52, 82),
                text_primary: Color32::from_rgb(238, 243, 252),
                text_secondary: Color32::from_rgb(154, 170, 200),
                accent_a: Color32::from_rgb(77, 148, 255),
                accent_b: Color32::from_rgb(164, 118, 255),
                accent_ok: Color32::from_rgb(56, 204, 144),
                accent_warn: Color32::from_rgb(245, 184, 65),
                accent_err: Color32::from_rgb(242, 92, 102),
            },
            Self::ObsidianSlate => SkinPalette {
                is_light: false,
                canvas: Color32::from_rgb(18, 19, 23),
                sidebar_bg: Color32::from_rgb(14, 15, 18),
                card_fill: Color32::from_rgb(27, 29, 35),
                card_border: Color32::from_rgb(52, 56, 68),
                widget_bg: Color32::from_rgb(36, 38, 46),
                widget_hover: Color32::from_rgb(48, 52, 64),
                text_primary: Color32::from_rgb(238, 240, 244),
                text_secondary: Color32::from_rgb(158, 164, 178),
                accent_a: Color32::from_rgb(148, 112, 255),
                accent_b: Color32::from_rgb(86, 182, 245),
                accent_ok: Color32::from_rgb(68, 208, 148),
                accent_warn: Color32::from_rgb(242, 188, 72),
                accent_err: Color32::from_rgb(240, 96, 108),
            },
            Self::ForestPine => SkinPalette {
                is_light: false,
                canvas: Color32::from_rgb(12, 22, 18),
                sidebar_bg: Color32::from_rgb(9, 17, 14),
                card_fill: Color32::from_rgb(19, 34, 28),
                card_border: Color32::from_rgb(40, 72, 58),
                widget_bg: Color32::from_rgb(26, 46, 38),
                widget_hover: Color32::from_rgb(36, 64, 52),
                text_primary: Color32::from_rgb(234, 246, 240),
                text_secondary: Color32::from_rgb(148, 182, 166),
                accent_a: Color32::from_rgb(64, 204, 140),
                accent_b: Color32::from_rgb(92, 196, 226),
                accent_ok: Color32::from_rgb(82, 224, 152),
                accent_warn: Color32::from_rgb(240, 192, 76),
                accent_err: Color32::from_rgb(238, 98, 102),
            },
            Self::PaperLight => SkinPalette {
                is_light: true,
                canvas: Color32::from_rgb(245, 247, 251),
                sidebar_bg: Color32::from_rgb(236, 240, 247),
                card_fill: Color32::from_rgb(255, 255, 255),
                card_border: Color32::from_rgb(210, 218, 232),
                widget_bg: Color32::from_rgb(238, 242, 249),
                widget_hover: Color32::from_rgb(224, 232, 246),
                text_primary: Color32::from_rgb(20, 26, 38),
                text_secondary: Color32::from_rgb(92, 104, 126),
                accent_a: Color32::from_rgb(38, 102, 222),
                accent_b: Color32::from_rgb(116, 72, 214),
                accent_ok: Color32::from_rgb(22, 148, 92),
                accent_warn: Color32::from_rgb(196, 126, 18),
                accent_err: Color32::from_rgb(206, 48, 58),
            },
            Self::WarmIvory => SkinPalette {
                is_light: true,
                canvas: Color32::from_rgb(248, 243, 234),
                sidebar_bg: Color32::from_rgb(240, 233, 220),
                card_fill: Color32::from_rgb(254, 251, 245),
                card_border: Color32::from_rgb(218, 206, 186),
                widget_bg: Color32::from_rgb(238, 230, 216),
                widget_hover: Color32::from_rgb(228, 216, 198),
                text_primary: Color32::from_rgb(38, 30, 22),
                text_secondary: Color32::from_rgb(114, 98, 82),
                accent_a: Color32::from_rgb(184, 92, 32),
                accent_b: Color32::from_rgb(56, 118, 152),
                accent_ok: Color32::from_rgb(38, 138, 86),
                accent_warn: Color32::from_rgb(194, 124, 24),
                accent_err: Color32::from_rgb(196, 54, 54),
            },
            Self::HighContrast => SkinPalette {
                is_light: false,
                canvas: Color32::BLACK,
                sidebar_bg: Color32::from_rgb(8, 8, 8),
                card_fill: Color32::from_rgb(14, 14, 14),
                card_border: Color32::from_rgb(200, 200, 200),
                widget_bg: Color32::from_rgb(24, 24, 24),
                widget_hover: Color32::from_rgb(48, 48, 48),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(216, 216, 216),
                accent_a: Color32::from_rgb(255, 214, 0),
                accent_b: Color32::from_rgb(0, 224, 255),
                accent_ok: Color32::from_rgb(0, 255, 128),
                accent_warn: Color32::from_rgb(255, 214, 0),
                accent_err: Color32::from_rgb(255, 80, 80),
            },
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        let p = self.palette();
        let theme_mode = if p.is_light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        ctx.set_theme(theme_mode);
        let mut style = (*ctx.style_of(theme_mode)).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.window_margin = Margin::same(14);
        style.spacing.interact_size = Vec2::new(40.0, 24.0);

        let mut visuals = if p.is_light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };

        visuals.panel_fill = p.canvas;
        visuals.window_fill = p.card_fill;
        visuals.extreme_bg_color = p.sidebar_bg;
        visuals.faint_bg_color = p.card_fill;
        visuals.override_text_color = Some(p.text_primary);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.window_stroke = Stroke::new(1.0, p.card_border);

        visuals.selection.bg_fill = p.accent_a;
        visuals.selection.stroke = Stroke::new(
            1.2,
            if self == Self::HighContrast {
                Color32::BLACK
            } else {
                Color32::WHITE
            },
        );

        visuals.widgets.noninteractive.bg_fill = p.card_fill;
        visuals.widgets.noninteractive.weak_bg_fill = p.card_fill;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

        visuals.widgets.inactive.bg_fill = p.widget_bg;
        visuals.widgets.inactive.weak_bg_fill = p.widget_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.card_border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

        visuals.widgets.hovered.bg_fill = p.widget_hover;
        visuals.widgets.hovered.weak_bg_fill = p.widget_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.2, p.accent_a);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, p.text_primary);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

        visuals.widgets.active.bg_fill = p.accent_a;
        visuals.widgets.active.weak_bg_fill = p.accent_a;
        visuals.widgets.active.bg_stroke = Stroke::new(1.2, p.accent_a);
        visuals.widgets.active.fg_stroke = Stroke::new(
            1.4,
            if self == Self::HighContrast {
                Color32::BLACK
            } else {
                Color32::WHITE
            },
        );
        visuals.widgets.active.corner_radius = CornerRadius::same(6);

        style.visuals = visuals;
        ctx.set_style_of(theme_mode, style);
    }
}

pub fn skin_card<R>(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(palette.card_fill)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, add_contents)
}

pub fn status_led(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

pub fn pill_badge(ui: &mut egui::Ui, palette: &SkinPalette, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(palette.card_fill)
        .stroke(Stroke::new(1.0, color))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                status_led(ui, color);
                ui.label(
                    egui::RichText::new(text)
                        .size(12.0)
                        .color(palette.text_primary),
                );
            });
        });
}

pub fn accent_button(ui: &mut egui::Ui, palette: &SkinPalette, label: &str) -> egui::Response {
    let text_col = if palette.is_light || palette.accent_a == Color32::from_rgb(255, 214, 0) {
        if palette.is_light {
            Color32::WHITE
        } else {
            Color32::BLACK
        }
    } else {
        Color32::WHITE
    };
    let btn = egui::Button::new(egui::RichText::new(label).strong().color(text_col))
        .fill(palette.accent_a)
        .stroke(Stroke::new(1.0, palette.accent_a))
        .corner_radius(CornerRadius::same(6));
    ui.add(btn)
}
