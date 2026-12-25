use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};
use serde::{Deserialize, Serialize};

pub use craft_biz_ui::skins::{
    paint_backdrop, skin_card, skin_settings_card, status_led, theme_toggle_button, BackdropStyle,
    SkinId, SkinPalette, SkinState,
};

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

pub fn error_color(palette: &SkinPalette) -> Color32 {
    if palette.is_light {
        Color32::from_rgb(206, 48, 58)
    } else {
        Color32::from_rgb(242, 92, 102)
    }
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
    let text_col = palette.tokens().on_accent;
    let btn = egui::Button::new(egui::RichText::new(label).strong().color(text_col))
        .fill(palette.accent_a)
        .stroke(Stroke::new(1.0, palette.accent_a))
        .corner_radius(CornerRadius::same(6));
    ui.add(btn)
}
