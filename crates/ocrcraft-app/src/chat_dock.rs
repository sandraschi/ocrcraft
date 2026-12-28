//! Collapsible right-sidebar AI Chat Dock (`Ctrl+J`) with live NDJSON streaming,
//! selectable personalities, 1-click OCR skills, Apply-to-OCR, and Markdown/JSON export.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, CornerRadius, Margin, Stroke, Vec2};

use crate::i18n::Catalog;
use crate::llm_chat::{
    format_chat_json, format_chat_markdown, ChatMessage, ChatPersonality, OcrSkill,
};
use crate::theme::{accent_button, error_color, status_led, SkinPalette};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatDockAction {
    None,
    SendPrompt(String),
    StopStream,
    RefreshModels,
    ApplyToOcr(String),
    ExportSaved(String),
    ExportError(String),
    PrefsChanged,
}

pub struct ChatDockState {
    pub open: bool,
    pub maximized: bool,
    pub show_skills: bool,
    pub personality: ChatPersonality,
    pub input: String,
    pub messages: Vec<ChatMessage>,
    pub streaming: bool,
    pub streaming_buf: String,
    pub cancel: Arc<AtomicBool>,
    pub last_error: Option<String>,
}

impl ChatDockState {
    pub fn new(open: bool, personality_id: &str) -> Self {
        Self {
            open,
            maximized: false,
            show_skills: true,
            personality: ChatPersonality::from_id(personality_id),
            input: String::new(),
            messages: Vec::new(),
            streaming: false,
            streaming_buf: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            last_error: None,
        }
    }

    pub fn push_stream_chunk(&mut self, chunk: &str) {
        self.streaming_buf.push_str(chunk);
    }

    pub fn finish_stream(&mut self, err: Option<String>) {
        self.streaming = false;
        let text = std::mem::take(&mut self.streaming_buf);
        let trimmed = text.trim().to_string();
        if !trimmed.is_empty() {
            self.messages.push(ChatMessage {
                role: "assistant".to_string(),
                content: trimmed,
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            });
        }
        self.last_error = err;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        catalog: &Catalog,
        ollama_host: &str,
        ollama_model: &mut String,
        discovered_models: &[String],
        doc_chars: usize,
        has_active_page: bool,
    ) -> ChatDockAction {
        if !self.open {
            return ChatDockAction::None;
        }
        let mut action = ChatDockAction::None;
        let default_w = if self.maximized { 620.0 } else { 355.0 };

        egui::Panel::right("ai_chat_dock")
            .resizable(true)
            .default_size(default_w)
            .min_size(290.0)
            .max_size(760.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.chassis)
                    .stroke(Stroke::new(0.9, palette.card_border))
                    .inner_margin(Margin::same(12)),
            )
            .show(ui, |ui| {
                // 1. Header bar
                ui.horizontal(|ui| {
                    status_led(
                        ui,
                        if self.streaming {
                            palette.accent_warn
                        } else {
                            palette.accent_ok
                        },
                    );
                    ui.label(
                        egui::RichText::new(catalog.tr("ui.nav.chat"))
                            .size(15.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("X").clicked() {
                            self.open = false;
                            action = ChatDockAction::PrefsChanged;
                        }
                        let max_lbl = if self.maximized { "<<" } else { ">>" };
                        if ui
                            .small_button(max_lbl)
                            .on_hover_text(catalog.tr("ui.chat.toggle_wide"))
                            .clicked()
                        {
                            self.maximized = !self.maximized;
                        }
                        if ui
                            .small_button("JSON")
                            .on_hover_text(catalog.tr("ui.chat.export_json"))
                            .clicked()
                            && !self.messages.is_empty()
                        {
                            if let Some(chosen) = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .set_file_name("ocrcraft_chat.json")
                                .save_file()
                            {
                                match format_chat_json(
                                    ollama_model,
                                    self.personality,
                                    &self.messages,
                                )
                                .and_then(|s| {
                                    std::fs::write(&chosen, s)
                                        .map_err(|e| format!("write failed: {e}"))
                                }) {
                                    Ok(()) => {
                                        action = ChatDockAction::ExportSaved(
                                            chosen.to_string_lossy().into_owned(),
                                        );
                                    }
                                    Err(e) => action = ChatDockAction::ExportError(e),
                                }
                            }
                        }
                        if ui
                            .small_button("MD")
                            .on_hover_text(catalog.tr("ui.chat.export_md"))
                            .clicked()
                            && !self.messages.is_empty()
                        {
                            if let Some(chosen) = rfd::FileDialog::new()
                                .add_filter("Markdown", &["md"])
                                .set_file_name("ocrcraft_chat.md")
                                .save_file()
                            {
                                let md = format_chat_markdown(
                                    ollama_model,
                                    self.personality,
                                    &self.messages,
                                );
                                match std::fs::write(&chosen, md) {
                                    Ok(()) => {
                                        action = ChatDockAction::ExportSaved(
                                            chosen.to_string_lossy().into_owned(),
                                        );
                                    }
                                    Err(e) => {
                                        action = ChatDockAction::ExportError(format!(
                                            "write failed: {e}"
                                        ))
                                    }
                                }
                            }
                        }
                        if ui.small_button(catalog.tr("ui.chat.clear")).clicked() {
                            self.messages.clear();
                            self.last_error = None;
                        }
                    });
                });

                ui.add_space(6.0);

                // 2. Personality + Model controls
                egui::Frame::new()
                    .fill(palette.card_fill)
                    .stroke(Stroke::new(1.0, palette.card_border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.small(
                                egui::RichText::new(catalog.tr("ui.chat.persona"))
                                    .color(palette.text_secondary),
                            );
                            let mut p = self.personality;
                            egui::ComboBox::from_id_salt("dock_personality")
                                .width(170.0)
                                .selected_text(catalog.tr(p.tr_key()))
                                .show_ui(ui, |ui| {
                                    for item in ChatPersonality::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut p,
                                                item,
                                                catalog.tr(item.tr_key()),
                                            )
                                            .changed()
                                        {
                                            self.personality = p;
                                            action = ChatDockAction::PrefsChanged;
                                        }
                                    }
                                });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.small(
                                egui::RichText::new(catalog.tr("ui.chat.model"))
                                    .color(palette.text_secondary),
                            );
                            if discovered_models.is_empty() {
                                ui.add(
                                    egui::TextEdit::singleline(ollama_model).desired_width(145.0),
                                );
                            } else {
                                egui::ComboBox::from_id_salt("dock_model")
                                    .width(155.0)
                                    .selected_text(ollama_model.as_str())
                                    .show_ui(ui, |ui| {
                                        for m in discovered_models {
                                            if ui
                                                .selectable_value(ollama_model, m.clone(), m)
                                                .changed()
                                            {
                                                action = ChatDockAction::PrefsChanged;
                                            }
                                        }
                                    });
                            }
                            if ui
                                .small_button(catalog.tr("ui.chat.sync"))
                                .on_hover_text(format!("Ollama @ {ollama_host}"))
                                .clicked()
                            {
                                action = ChatDockAction::RefreshModels;
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            status_led(
                                ui,
                                if doc_chars > 0 {
                                    palette.accent_ok
                                } else {
                                    palette.accent_warn
                                },
                            );
                            let ctx_txt = if doc_chars > 0 {
                                format!("OCR: {doc_chars} chars")
                            } else {
                                catalog.tr("ui.chat.no_context").to_string()
                            };
                            ui.small(egui::RichText::new(ctx_txt).color(palette.text_secondary));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let sk_lbl = if self.show_skills {
                                        catalog.tr("ui.chat.skills_hide")
                                    } else {
                                        catalog.tr("ui.chat.skills_show")
                                    };
                                    if ui.small_button(sk_lbl).clicked() {
                                        self.show_skills = !self.show_skills;
                                    }
                                },
                            );
                        });
                    });

                // 3. 1-Click OCR Skills bar
                if self.show_skills {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                        for skill in OcrSkill::ALL {
                            if ui
                                .add_enabled(
                                    !self.streaming,
                                    egui::Button::new(
                                        egui::RichText::new(catalog.tr(skill.tr_key()))
                                            .size(11.5)
                                            .color(palette.text_primary),
                                    )
                                    .fill(palette.card_fill)
                                    .corner_radius(CornerRadius::same(12)),
                                )
                                .clicked()
                            {
                                action = ChatDockAction::SendPrompt(skill.prompt().to_string());
                            }
                        }
                    });
                }

                ui.add_space(6.0);
                ui.separator();

                // 4. Streaming conversation feed
                let feed_height = (ui.available_height() - 108.0).max(140.0);
                egui::ScrollArea::vertical()
                    .id_salt("ai_chat_dock_feed")
                    .max_height(feed_height)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.messages.is_empty() && !self.streaming {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new(catalog.tr("ui.chat.empty_hint"))
                                    .size(12.5)
                                    .color(palette.text_secondary),
                            );
                        }
                        for msg in &self.messages {
                            let is_user = msg.role == "user";
                            let border = if is_user {
                                palette.accent_a
                            } else {
                                palette.card_border
                            };
                            egui::Frame::new()
                                .fill(palette.card_fill)
                                .stroke(Stroke::new(1.0, border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(if is_user {
                                                catalog.tr("ui.chat.you")
                                            } else {
                                                catalog.tr("ui.chat.assistant")
                                            })
                                            .size(11.5)
                                            .strong()
                                            .color(
                                                if is_user {
                                                    palette.accent_a
                                                } else {
                                                    palette.accent_ok
                                                },
                                            ),
                                        );
                                        if !msg.timestamp.is_empty() {
                                            ui.small(
                                                egui::RichText::new(&msg.timestamp)
                                                    .color(palette.text_secondary),
                                            );
                                        }
                                        if !is_user {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button(catalog.tr("ui.chat.copy"))
                                                        .clicked()
                                                    {
                                                        ui.ctx().copy_text(msg.content.clone());
                                                    }
                                                    if has_active_page
                                                        && ui
                                                            .small_button(
                                                                catalog.tr("ui.chat.apply_ocr"),
                                                            )
                                                            .clicked()
                                                    {
                                                        action = ChatDockAction::ApplyToOcr(
                                                            msg.content.clone(),
                                                        );
                                                    }
                                                },
                                            );
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(&msg.content)
                                            .size(12.8)
                                            .color(palette.text_primary),
                                    );
                                });
                            ui.add_space(6.0);
                        }

                        if self.streaming {
                            egui::Frame::new()
                                .fill(palette.card_fill)
                                .stroke(Stroke::new(1.0, palette.accent_warn))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            egui::RichText::new(catalog.tr("ui.chat.streaming"))
                                                .size(11.5)
                                                .strong()
                                                .color(palette.accent_warn),
                                        );
                                    });
                                    if !self.streaming_buf.is_empty() {
                                        ui.add_space(4.0);
                                        ui.label(
                                            egui::RichText::new(&self.streaming_buf)
                                                .size(12.8)
                                                .color(palette.text_primary),
                                        );
                                    }
                                });
                        }

                        if let Some(err) = &self.last_error {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(err)
                                    .size(12.0)
                                    .color(error_color(palette)),
                            );
                        }
                    });

                ui.separator();

                // 5. Composer + Send / Stop
                let enter_send =
                    ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                let resp = ui.add(
                    egui::TextEdit::multiline(&mut self.input)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .hint_text(catalog.tr("ui.chat.input_hint")),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.small(egui::RichText::new("Ctrl+J").color(palette.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.streaming {
                            if ui
                                .button(
                                    egui::RichText::new(catalog.tr("ui.chat.stop"))
                                        .strong()
                                        .color(error_color(palette)),
                                )
                                .clicked()
                            {
                                self.cancel.store(true, Ordering::Relaxed);
                                action = ChatDockAction::StopStream;
                            }
                        } else {
                            let trigger = (resp.has_focus() && enter_send)
                                || accent_button(ui, palette, catalog.tr("ui.chat.send")).clicked();
                            if trigger && !self.input.trim().is_empty() {
                                let prompt = std::mem::take(&mut self.input);
                                action = ChatDockAction::SendPrompt(prompt.trim().to_string());
                            }
                        }
                    });
                });
            });

        action
    }
}
