//! In-app Craft Help Center modal with tabbed topics, searchable 39-command reference,
//! keyboard shortcuts, and About / StoryTold independence notice.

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
                            ui.set_min_width(170.0);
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
                            ui.set_min_width(580.0);
                            match self.tab {
                                HelpTab::Quickstart => draw_quickstart(ui, palette),
                                HelpTab::BookAndDuplex => draw_book_help(ui, palette),
                                HelpTab::PhotoAndFilm => draw_photo_help(ui, palette),
                                HelpTab::Shortcuts => draw_shortcuts(ui, palette),
                                HelpTab::Commands => {
                                    draw_commands(ui, palette, &mut self.cmd_filter)
                                }
                                HelpTab::About => draw_about(ui, palette),
                            }
                        });
                });
            });
        self.open = still_open;
    }
}

fn draw_quickstart(ui: &mut egui::Ui, palette: &SkinPalette) {
    ui.label(
        egui::RichText::new("Quickstart Guide")
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("1. Capture or Drop Any Document")
                .strong()
                .color(palette.accent_ok),
        );
        ui.label("Drop PNG, JPEG, TIFF, BMP, or multi-page PDF files onto the window, click Open Image/PDF, or click Scan Page / Photocopy in the left rail.");
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("2. Run Offline OCR & Edit")
                .strong()
                .color(palette.accent_a),
        );
        ui.label("Windows WinRT OCR runs 100% offline by default (auto never uploads to cloud). Switch engines in the Workspace toolbar to use local Ollama Vision or BYOK Mistral/DeepSeek.");
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("3. Export, File, or Chat")
                .strong()
                .color(palette.accent_b),
        );
        ui.label("Export to word-aligned Searchable PDF, DOCX, RTF, XLSX, or EPUB 3. File into the local SQLite FTS5 Corpus Depot, publish to WikiCraft, or ask questions in the Ollama Chat tab.");
    });
}

fn draw_book_help(ui: &mut egui::Ui, palette: &SkinPalette) {
    ui.label(
        egui::RichText::new("Book Scan Studio & Duplex ADF")
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("Paperback Flatbed Spreads")
                .strong()
                .color(palette.accent_a),
        );
        ui.label("Enable 'Auto-Split Book Spreads' in Settings or the Book Scan view. Lay an open book flat on the glass and scan: OCRCraft detects the dark spine gutter, splits left and right pages cleanly, and supports RTL reading order.");
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("Document Feeders & Duplex")
                .strong()
                .color(palette.accent_ok),
        );
        ui.label("Choose Source = Feeder and toggle Duplex in Settings or Book Scan for automatic double-sided ADF capture (WinRT and AirScan/eSCL). For simplex feeders, scan odd and even stacks and combine with scan.interleave_duplex.");
    });
}

fn draw_photo_help(ui: &mut egui::Ui, palette: &SkinPalette) {
    ui.label(
        egui::RichText::new("Photo & Slide Restoration + PhotoCraft / LightCraft")
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("Film & Slide Pipeline")
                .strong()
                .color(palette.accent_a),
        );
        ui.label("- Invert Negative: removes C-41 orange film base mask or inverts B&W negatives.\n- Split Bed Photos: auto-crops multiple prints or mounted 35mm slides from one flatbed scan.\n- IR Clean: uses a paired monochrome infrared scan (or explicit RGBI alpha_is_ir=true) to remove dust/scratches on dye-based C-41/E-6 films (not silver B&W or Kodachrome).\n- Restore Fading & Reduce Grain: corrects archival magenta/cyan casts and smooths film grain while preserving edges.");
    });
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label(
            egui::RichText::new("StoryTold Ecosystem Handoff")
                .strong()
                .color(palette.accent_b),
        );
        ui.label("Click 'Open in PhotoCraft' or 'Open in LightCraft' to stage a lossless copy + JSON metadata sidecar and launch the installed app automatically.");
    });
}

fn draw_shortcuts(ui: &mut egui::Ui, palette: &SkinPalette) {
    ui.label(
        egui::RichText::new("Keyboard Shortcuts")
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
                for (keys, desc) in [
                    ("F1", "Open Help Center"),
                    ("Ctrl + O", "Open Image or PDF file"),
                    ("Ctrl + Shift + S", "Scan Page from active scanner"),
                    ("Ctrl + B", "Toggle Sidebar / Topbar navigation layout"),
                    ("Ctrl + J", "Toggle AI Chat Dock (right sidebar)"),
                    ("Ctrl + Shift + T", "Toggle Light / Dark theme"),
                    ("Escape", "Close Welcome Screen or Help Center"),
                ] {
                    ui.label(
                        egui::RichText::new(keys)
                            .monospace()
                            .strong()
                            .color(palette.accent_a),
                    );
                    ui.label(desc);
                    ui.end_row();
                }
            });
    });
}

fn draw_commands(ui: &mut egui::Ui, palette: &SkinPalette, filter: &mut String) {
    let cat = command_catalog();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("Command Catalog ({} CLI & MCP Tools)", cat.len()))
                .size(18.0)
                .strong()
                .color(palette.text_primary),
        );
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("Filter:");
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
                    if !q.is_empty()
                        && !spec.id.to_ascii_lowercase().contains(&q)
                        && !spec.description.to_ascii_lowercase().contains(&q)
                    {
                        continue;
                    }
                    ui.label(
                        egui::RichText::new(&spec.id)
                            .monospace()
                            .strong()
                            .color(palette.accent_a),
                    );
                    ui.label(&spec.description);
                    ui.end_row();
                }
            });
    });
}

fn draw_about(ui: &mut egui::Ui, palette: &SkinPalette) {
    ui.label(
        egui::RichText::new(format!("OCRCraft v{}", env!("CARGO_PKG_VERSION")))
            .size(18.0)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(8.0);
    skin_card(ui, palette, |ui| {
        ui.label("Offline-first, pure-Rust desktop OCR, scanning, book digitization, PDF studio, and photo/slide restoration suite.");
        ui.add_space(8.0);
        ui.label("Architecture: ocrcraft-core (L1) + ocrcraft-mcp (L2 CLI/MCP, 39 tools) + ocrcraft-app (L3 egui 0.37 GPU desktop).");
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Independent community Craft app by Sandra Schipal. Not affiliated with or endorsed by StoryTold / ArtCraft Studio.")
                .color(palette.text_secondary),
        );
    });
}
