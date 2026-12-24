use eframe::egui;
use serde::{Deserialize, Serialize};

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
        matches!(
            self,
            Self::MidnightBlue | Self::ObsidianSlate | Self::ForestPine | Self::HighContrast
        )
    }

    pub fn toggle_light_dark(self) -> Self {
        if self.is_dark() {
            Self::PaperLight
        } else {
            Self::MidnightBlue
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        let mut visuals = if self.is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        match self {
            Self::MidnightBlue => {
                visuals.panel_fill = egui::Color32::from_rgb(12, 16, 26);
                visuals.window_fill = egui::Color32::from_rgb(18, 25, 42);
                visuals.override_text_color = Some(egui::Color32::from_rgb(240, 244, 252));
                visuals.selection.bg_fill = egui::Color32::from_rgb(47, 94, 209);
            }
            Self::ObsidianSlate => {
                visuals.panel_fill = egui::Color32::from_rgb(18, 18, 20);
                visuals.window_fill = egui::Color32::from_rgb(26, 26, 30);
                visuals.override_text_color = Some(egui::Color32::from_rgb(236, 236, 240));
                visuals.selection.bg_fill = egui::Color32::from_rgb(120, 82, 224);
            }
            Self::ForestPine => {
                visuals.panel_fill = egui::Color32::from_rgb(12, 22, 18);
                visuals.window_fill = egui::Color32::from_rgb(18, 34, 28);
                visuals.override_text_color = Some(egui::Color32::from_rgb(235, 246, 240));
                visuals.selection.bg_fill = egui::Color32::from_rgb(38, 138, 92);
            }
            Self::PaperLight => {
                visuals.panel_fill = egui::Color32::from_rgb(247, 248, 250);
                visuals.window_fill = egui::Color32::from_rgb(255, 255, 255);
                visuals.override_text_color = Some(egui::Color32::from_rgb(22, 26, 34));
                visuals.selection.bg_fill = egui::Color32::from_rgb(43, 99, 219);
            }
            Self::WarmIvory => {
                visuals.panel_fill = egui::Color32::from_rgb(248, 244, 235);
                visuals.window_fill = egui::Color32::from_rgb(253, 250, 243);
                visuals.override_text_color = Some(egui::Color32::from_rgb(38, 32, 24));
                visuals.selection.bg_fill = egui::Color32::from_rgb(180, 95, 36);
            }
            Self::HighContrast => {
                visuals.panel_fill = egui::Color32::BLACK;
                visuals.window_fill = egui::Color32::from_rgb(8, 8, 8);
                visuals.override_text_color = Some(egui::Color32::WHITE);
                visuals.selection.bg_fill = egui::Color32::from_rgb(255, 210, 0);
                visuals.selection.stroke = egui::Stroke::new(2.0, egui::Color32::WHITE);
            }
        }
        ctx.set_visuals(visuals);
    }
}
