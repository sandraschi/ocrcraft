//! Corpus Depot Master-Detail Archival Studio:
//! Tag filter chips, full-text FTS5 search, clickable document cards,
//! and a rich right-hand Document Inspector with Workspace/Compare/AI/Export/WikiCraft/Delete actions.

use std::collections::BTreeSet;
use std::path::Path;

use eframe::egui::{self, CornerRadius, Margin, Stroke, Vec2};
use ocrcraft_core::corpus::CorpusDocument;

use crate::i18n::Catalog;
use crate::theme::{accent_button, error_color, pill_badge, skin_card, SkinPalette};

#[derive(Debug, Clone)]
pub enum CorpusAction {
    None,
    Refresh,
    OpenInWorkspace(CorpusDocument),
    SendToCompareLeft(CorpusDocument),
    SendToCompareRight(CorpusDocument),
    AskAi(CorpusDocument),
    ExportDocx(CorpusDocument),
    ExportRtf(CorpusDocument),
    ExportMd(CorpusDocument),
    PublishWikiCraft(CorpusDocument),
    DeleteDoc(String),
}

#[derive(Debug, Default)]
pub struct CorpusUiState {
    pub selected_id: Option<String>,
    pub active_tag: Option<String>,
    pub confirm_delete_id: Option<String>,
}

impl CorpusUiState {
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        catalog: &Catalog,
        query: &mut String,
        docs: &[CorpusDocument],
    ) -> CorpusAction {
        let mut action = CorpusAction::None;

        // Collect all unique tags for filter chips
        let mut all_tags = BTreeSet::new();
        for d in docs {
            for t in &d.tags {
                let clean = t.trim();
                if !clean.is_empty() {
                    all_tags.insert(clean.to_string());
                }
            }
        }

        // Filter docs by active tag chip
        let filtered: Vec<&CorpusDocument> = docs
            .iter()
            .filter(|d| match &self.active_tag {
                Some(tag) => d.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)),
                None => true,
            })
            .collect();

        // Keep selection valid (auto-select first filtered doc if none selected)
        if let Some(ref sel) = self.selected_id {
            if !filtered.iter().any(|d| &d.id == sel) {
                self.selected_id = filtered.first().map(|d| d.id.clone());
                self.confirm_delete_id = None;
            }
        } else if let Some(first) = filtered.first() {
            self.selected_id = Some(first.id.clone());
        }

        // 1. Top Search, Count KPI, Refresh & Tag Filter Bar
        skin_card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(catalog.tr("ui.nav.corpus"))
                        .size(16.0)
                        .strong()
                        .color(palette.text_primary),
                );
                pill_badge(
                    ui,
                    palette,
                    &format!("{}/{}", filtered.len(), docs.len()),
                    palette.accent_a,
                );
                ui.add_space(6.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(query)
                        .desired_width(260.0)
                        .hint_text(catalog.tr("ui.corpus.search_hint")),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    action = CorpusAction::Refresh;
                }
                if !query.is_empty() && ui.small_button("X").clicked() {
                    query.clear();
                    action = CorpusAction::Refresh;
                }
                if ui.button(catalog.tr("ui.action.search")).clicked() {
                    action = CorpusAction::Refresh;
                }
                if ui.button(catalog.tr("ui.corpus.refresh")).clicked() {
                    action = CorpusAction::Refresh;
                }
            });

            if !all_tags.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                    let all_active = self.active_tag.is_none();
                    if tag_chip(ui, palette, catalog.tr("ui.corpus.all_tags"), all_active) {
                        self.active_tag = None;
                    }
                    for tag in &all_tags {
                        let is_sel = self.active_tag.as_deref() == Some(tag.as_str());
                        if tag_chip(ui, palette, tag, is_sel) {
                            self.active_tag = if is_sel { None } else { Some(tag.clone()) };
                        }
                    }
                });
            }
        });

        ui.add_space(8.0);

        // 2. Master-Detail Split View
        if filtered.is_empty() {
            skin_card(ui, palette, |ui| {
                ui.add_space(20.0);
                ui.label(
                    egui::RichText::new(catalog.tr("ui.corpus.empty"))
                        .size(14.0)
                        .color(palette.text_secondary),
                );
                ui.add_space(20.0);
            });
            return action;
        }

        let panel_h = (ui.available_height() - 8.0).max(260.0);
        ui.columns(2, |cols| {
            // Left: Clickable Document Cards
            egui::ScrollArea::vertical()
                .id_salt("corpus_master_list")
                .max_height(panel_h)
                .auto_shrink([false, false])
                .show(&mut cols[0], |ui| {
                    for doc in &filtered {
                        let is_sel = self.selected_id.as_deref() == Some(doc.id.as_str());
                        let stroke = if is_sel {
                            Stroke::new(1.8, palette.accent_a)
                        } else {
                            Stroke::new(1.0, palette.card_border)
                        };
                        let resp = egui::Frame::new()
                            .fill(palette.card_fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width((ui.available_width() - 4.0).max(180.0));
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&doc.title)
                                            .size(13.8)
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let date_short: String =
                                                doc.created_at.chars().take(10).collect();
                                            ui.small(
                                                egui::RichText::new(date_short)
                                                    .color(palette.text_secondary),
                                            );
                                        },
                                    );
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.small(
                                        egui::RichText::new(&doc.engine)
                                            .monospace()
                                            .color(palette.accent_ok),
                                    );
                                    for tag in doc.tags.iter().take(4) {
                                        ui.small(
                                            egui::RichText::new(format!("#{tag}"))
                                                .color(palette.accent_b),
                                        );
                                    }
                                });
                                let snippet: String =
                                    doc.ocr_text.replace('\n', " ").chars().take(125).collect();
                                if !snippet.is_empty() {
                                    ui.add_space(2.0);
                                    ui.label(
                                        egui::RichText::new(snippet)
                                            .size(12.0)
                                            .color(palette.text_secondary),
                                    );
                                }
                            })
                            .response
                            .interact(egui::Sense::click());

                        if resp.clicked() {
                            self.selected_id = Some(doc.id.clone());
                            self.confirm_delete_id = None;
                        }
                        ui.add_space(6.0);
                    }
                });

            // Right: Document Inspector
            if let Some(doc) = self
                .selected_id
                .as_deref()
                .and_then(|id| filtered.iter().copied().find(|d| d.id == id))
            {
                skin_card(&mut cols[1], palette, |ui| {
                    ui.set_min_height((panel_h - 24.0).max(240.0));
                    ui.label(
                        egui::RichText::new(&doc.title)
                            .size(16.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.small(
                            egui::RichText::new(&doc.id)
                                .monospace()
                                .color(palette.text_secondary),
                        );
                        ui.small("|");
                        ui.small(
                            egui::RichText::new(&doc.engine)
                                .monospace()
                                .color(palette.accent_ok),
                        );
                        ui.small("|");
                        let ts: String = doc.created_at.chars().take(19).collect();
                        ui.small(egui::RichText::new(ts).color(palette.text_secondary));
                    });

                    if !doc.tags.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for t in &doc.tags {
                                pill_badge(ui, palette, t, palette.accent_b);
                            }
                        });
                    }

                    if !doc.source_path.trim().is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.small(
                                egui::RichText::new(&doc.source_path)
                                    .monospace()
                                    .color(palette.text_secondary),
                            );
                            if Path::new(&doc.source_path).exists()
                                && ui.small_button(catalog.tr("ui.corpus.reveal")).clicked()
                            {
                                #[cfg(target_os = "windows")]
                                {
                                    let _ = std::process::Command::new("explorer.exe")
                                        .arg(format!("/select,{}", doc.source_path))
                                        .spawn();
                                }
                            }
                        });
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Primary & Secondary Action Toolbar
                    ui.horizontal_wrapped(|ui| {
                        if accent_button(ui, palette, catalog.tr("ui.corpus.open_ws")).clicked() {
                            action = CorpusAction::OpenInWorkspace(doc.clone());
                        }
                        if ui.button(catalog.tr("ui.corpus.ask_ai")).clicked() {
                            action = CorpusAction::AskAi(doc.clone());
                        }
                        if ui.button(catalog.tr("ui.chat.copy")).clicked() {
                            ui.ctx().copy_text(doc.ocr_text.clone());
                        }
                        if ui.button(catalog.tr("ui.corpus.cmp_left")).clicked() {
                            action = CorpusAction::SendToCompareLeft(doc.clone());
                        }
                        if ui.button(catalog.tr("ui.corpus.cmp_right")).clicked() {
                            action = CorpusAction::SendToCompareRight(doc.clone());
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("DOCX").clicked() {
                            action = CorpusAction::ExportDocx(doc.clone());
                        }
                        if ui.small_button("RTF").clicked() {
                            action = CorpusAction::ExportRtf(doc.clone());
                        }
                        if ui.small_button("MD").clicked() {
                            action = CorpusAction::ExportMd(doc.clone());
                        }
                        if ui
                            .small_button(catalog.tr("ui.action.send_wikicraft"))
                            .clicked()
                        {
                            action = CorpusAction::PublishWikiCraft(doc.clone());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let armed = self.confirm_delete_id.as_deref() == Some(doc.id.as_str());
                            if armed {
                                if ui
                                    .small_button(
                                        egui::RichText::new(catalog.tr("ui.corpus.confirm_del"))
                                            .strong()
                                            .color(error_color(palette)),
                                    )
                                    .clicked()
                                {
                                    action = CorpusAction::DeleteDoc(doc.id.clone());
                                    self.confirm_delete_id = None;
                                }
                            } else if ui
                                .small_button(
                                    egui::RichText::new(catalog.tr("ui.corpus.delete"))
                                        .color(error_color(palette)),
                                )
                                .clicked()
                            {
                                self.confirm_delete_id = Some(doc.id.clone());
                            }
                        });
                    });

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Full scrollable OCR text viewer
                    let mut text_view = doc.ocr_text.clone();
                    let text_h = (ui.available_height() - 28.0).max(120.0);
                    egui::ScrollArea::vertical()
                        .id_salt("corpus_inspector_text")
                        .max_height(text_h)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut text_view)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(12),
                            );
                        });
                    ui.add_space(4.0);
                    let word_count = doc.ocr_text.split_whitespace().count();
                    let char_count = doc.ocr_text.chars().count();
                    ui.small(
                        egui::RichText::new(format!("{word_count} words  |  {char_count} chars"))
                            .color(palette.text_secondary),
                    );
                });
            }
        });

        action
    }
}

fn tag_chip(ui: &mut egui::Ui, palette: &SkinPalette, label: &str, active: bool) -> bool {
    let text_col = if active {
        palette.tokens().on_accent
    } else {
        palette.text_primary
    };
    let fill = if active {
        palette.accent_a
    } else {
        palette.chassis
    };
    let btn = egui::Button::new(egui::RichText::new(label).size(11.5).color(text_col))
        .fill(fill)
        .stroke(Stroke::new(
            1.0,
            if active {
                palette.accent_a
            } else {
                palette.card_border
            },
        ))
        .corner_radius(CornerRadius::same(12));
    ui.add(btn).clicked()
}
