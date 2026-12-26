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

/// Notes that need attention; readable on a card in every skin.
pub fn warn_color(palette: &SkinPalette) -> Color32 {
    if palette.is_light {
        Color32::from_rgb(146, 78, 0)
    } else {
        Color32::from_rgb(255, 184, 77)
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

/// The name a screen reader says for a list that shows only its value.
pub fn name_control(response: &egui::Response, name: &str) {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_label(name));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let c = egui::Rgba::from(c);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
    }

    #[test]
    fn warnings_are_readable_in_every_skin() {
        for skin in SkinId::ALL {
            let palette = SkinState {
                skin,
                ..Default::default()
            }
            .palette();
            let (a, b) = (
                luminance(warn_color(&palette)),
                luminance(palette.card_fill),
            );
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(contrast >= 4.5, "{}: {contrast}", skin.label());
        }
    }
}
