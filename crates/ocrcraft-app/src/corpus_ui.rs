//! Corpus Depot Master-Detail Archival Studio:
//! Tag, engine and date filters, full-text FTS5 search, sorting, paging, clickable document cards,
//! and a rich right-hand Document Inspector with Workspace/Compare/AI/Export/WikiCraft/Delete actions.

use std::path::Path;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use eframe::egui::{self, CornerRadius, Margin, Stroke, Vec2};
use ocrcraft_core::corpus::{
    CorpusDocument, CorpusFacets, CorpusPage, CorpusQuery, CorpusSort, CorpusStore,
};
use ocrcraft_core::CoreError;

use crate::i18n::Catalog;
use crate::theme::{accent_button, error_color, pill_badge, skin_card, SkinPalette};

const PAGE_SIZES: [usize; 3] = [25, 50, 100];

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DateRange {
    Any,
    Today,
    Week,
    Month,
    Year,
}

impl DateRange {
    const ALL: [Self; 5] = [Self::Any, Self::Today, Self::Week, Self::Month, Self::Year];

    fn key(self) -> &'static str {
        match self {
            Self::Any => "ui.corpus.date_any",
            Self::Today => "ui.corpus.date_today",
            Self::Week => "ui.corpus.date_week",
            Self::Month => "ui.corpus.date_month",
            Self::Year => "ui.corpus.date_year",
        }
    }

    /// First local day in the range; "last 7 days" includes today.
    fn first_day(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            Self::Any => None,
            Self::Today => Some(today),
            Self::Week => today.checked_sub_days(Days::new(6)),
            Self::Month => today.checked_sub_days(Days::new(29)),
            Self::Year => NaiveDate::from_ymd_opt(today.year(), 1, 1),
        }
    }

    /// Start of the range as the UTC text prefix the database compares with.
    fn created_from(self) -> Option<String> {
        let day = self.first_day(Local::now().date_naive())?;
        let start = Local
            .from_local_datetime(&day.and_time(NaiveTime::MIN))
            .earliest()?;
        Some(
            start
                .with_timezone(&Utc)
                .format("%Y-%m-%dT%H:%M:%S")
                .to_string(),
        )
    }
}

fn sort_key(sort: CorpusSort) -> &'static str {
    match sort {
        CorpusSort::Newest => "ui.corpus.sort_newest",
        CorpusSort::Oldest => "ui.corpus.sort_oldest",
        CorpusSort::TitleAsc => "ui.corpus.sort_title_az",
        CorpusSort::TitleDesc => "ui.corpus.sort_title_za",
        CorpusSort::Relevance => "ui.corpus.sort_best",
    }
}

/// Stored times are UTC; show them in the user's time zone.
fn local_time(created_at: &str, format: &str) -> String {
    DateTime::parse_from_rfc3339(created_at).map_or_else(
        |_| created_at.to_string(),
        |t| t.with_timezone(&Local).format(format).to_string(),
    )
}

#[derive(Debug)]
pub struct CorpusUiState {
    /// False when the list has to be read again before drawing.
    pub loaded: bool,
    query: CorpusQuery,
    range: DateRange,
    page: CorpusPage,
    facets: CorpusFacets,
    selected_id: Option<String>,
    confirm_delete_id: Option<String>,
}

impl Default for CorpusUiState {
    fn default() -> Self {
        Self {
            loaded: false,
            query: CorpusQuery {
                limit: Some(PAGE_SIZES[0]),
                ..CorpusQuery::default()
            },
            range: DateRange::Any,
            page: CorpusPage::default(),
            facets: CorpusFacets::default(),
            selected_id: None,
            confirm_delete_id: None,
        }
    }
}

impl CorpusUiState {
    /// Read the current page and the filter values from the database.
    pub fn reload(&mut self, store: &CorpusStore) -> Result<(), CoreError> {
        self.loaded = true;
        self.facets = store.facets()?;
        // Drop filters whose last document is gone.
        self.query.tag.take_if(|t| !self.facets.tags.contains(t));
        self.query
            .engine
            .take_if(|e| !self.facets.engines.contains(e));
        self.query.created_from = self.range.created_from();
        self.page = store.query_page(&self.query)?;
        if self.page.documents.is_empty() && self.page.total > 0 {
            // The page we were on no longer exists, for example after a delete.
            self.query.offset = (self.page_count() - 1) * self.page_size();
            self.page = store.query_page(&self.query)?;
        }
        let selected_visible = self
            .selected_id
            .as_ref()
            .is_some_and(|id| self.page.documents.iter().any(|d| &d.id == id));
        if !selected_visible {
            self.selected_id = self.page.documents.first().map(|d| d.id.clone());
            self.confirm_delete_id = None;
        }
        Ok(())
    }

    fn page_size(&self) -> usize {
        self.query.limit.unwrap_or(PAGE_SIZES[0]).max(1)
    }

    fn page_count(&self) -> usize {
        self.page.total.div_ceil(self.page_size()).max(1)
    }

    fn has_filters(&self) -> bool {
        !self.query.text.trim().is_empty()
            || self.query.tag.is_some()
            || self.query.engine.is_some()
            || self.range != DateRange::Any
    }

    fn clear_filters(&mut self) {
        self.query.text.clear();
        self.query.tag = None;
        self.query.engine = None;
        self.range = DateRange::Any;
    }

    /// Ask for a reload if the user changed anything; a new filter starts at page one.
    fn note_changes(&mut self, before: &CorpusQuery, range_before: DateRange) {
        let had_text = !before.text.trim().is_empty();
        let has_text = !self.query.text.trim().is_empty();
        if has_text && !had_text {
            self.query.sort = CorpusSort::Relevance;
        } else if !has_text && self.query.sort == CorpusSort::Relevance {
            self.query.sort = CorpusSort::Newest;
        }
        let same_filters = CorpusQuery {
            offset: self.query.offset,
            ..before.clone()
        } == self.query
            && range_before == self.range;
        if !same_filters {
            self.query.offset = 0;
        }
        if !same_filters || before.offset != self.query.offset {
            self.loaded = false;
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        catalog: &Catalog,
    ) -> CorpusAction {
        let query_before = self.query.clone();
        let range_before = self.range;
        let docs = std::mem::take(&mut self.page.documents);

        let mut action = CorpusAction::None;
        skin_card(ui, palette, |ui| {
            if self.draw_filters(ui, palette, catalog) {
                action = CorpusAction::Refresh;
            }
        });
        ui.add_space(8.0);
        if docs.is_empty() {
            skin_card(ui, palette, |ui| {
                ui.add_space(20.0);
                ui.label(
                    egui::RichText::new(catalog.tr("ui.corpus.empty"))
                        .size(14.0)
                        .color(palette.text_secondary),
                );
                if self.has_filters() {
                    ui.add_space(8.0);
                    if ui.button(catalog.tr("ui.corpus.clear_filters")).clicked() {
                        self.clear_filters();
                    }
                }
                ui.add_space(20.0);
            });
        } else {
            let doc_action = self.draw_documents(ui, palette, catalog, &docs);
            if !matches!(doc_action, CorpusAction::None) {
                action = doc_action;
            }
        }

        self.page.documents = docs;
        self.note_changes(&query_before, range_before);
        action
    }

    /// Search, filter, sort and page controls. Returns true when a refresh was asked for.
    fn draw_filters(
        &mut self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        catalog: &Catalog,
    ) -> bool {
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(catalog.tr("ui.nav.corpus"))
                    .size(16.0)
                    .strong()
                    .color(palette.text_primary),
            );
            pill_badge(ui, palette, &self.page.total.to_string(), palette.accent_a);
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.query.text)
                    .desired_width(260.0)
                    .hint_text(catalog.tr("ui.corpus.search_hint")),
            );
            if !self.query.text.is_empty() && ui.small_button("X").clicked() {
                self.query.text.clear();
            }
            refresh = ui.button(catalog.tr("ui.corpus.refresh")).clicked();
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("corpus_sort")
                .selected_text(catalog.tr(sort_key(self.query.sort)))
                .show_ui(ui, |ui| {
                    let searching = !self.query.text.trim().is_empty();
                    for sort in [
                        CorpusSort::Relevance,
                        CorpusSort::Newest,
                        CorpusSort::Oldest,
                        CorpusSort::TitleAsc,
                        CorpusSort::TitleDesc,
                    ] {
                        if sort != CorpusSort::Relevance || searching {
                            ui.selectable_value(
                                &mut self.query.sort,
                                sort,
                                catalog.tr(sort_key(sort)),
                            );
                        }
                    }
                });
            egui::ComboBox::from_id_salt("corpus_date")
                .selected_text(catalog.tr(self.range.key()))
                .show_ui(ui, |ui| {
                    for range in DateRange::ALL {
                        ui.selectable_value(&mut self.range, range, catalog.tr(range.key()));
                    }
                });
            let all_engines = catalog.tr("ui.corpus.all_engines");
            egui::ComboBox::from_id_salt("corpus_engine")
                .selected_text(self.query.engine.as_deref().unwrap_or(all_engines))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.query.engine, None, all_engines);
                    for engine in &self.facets.engines {
                        ui.selectable_value(&mut self.query.engine, Some(engine.clone()), engine);
                    }
                });

            ui.separator();
            let (size, pages) = (self.page_size(), self.page_count());
            let current = self.query.offset / size + 1;
            if ui
                .add_enabled(current > 1, egui::Button::new(catalog.tr("ui.corpus.prev")))
                .clicked()
            {
                self.query.offset = self.query.offset.saturating_sub(size);
            }
            ui.label(
                catalog
                    .tr("ui.corpus.page_of")
                    .replace("{page}", &current.to_string())
                    .replace("{pages}", &pages.to_string()),
            );
            if ui
                .add_enabled(
                    current < pages,
                    egui::Button::new(catalog.tr("ui.corpus.next")),
                )
                .clicked()
            {
                self.query.offset += size;
            }
            let per_page = |n: usize| {
                catalog
                    .tr("ui.corpus.per_page")
                    .replace("{count}", &n.to_string())
            };
            egui::ComboBox::from_id_salt("corpus_page_size")
                .selected_text(per_page(size))
                .show_ui(ui, |ui| {
                    for n in PAGE_SIZES {
                        ui.selectable_value(&mut self.query.limit, Some(n), per_page(n));
                    }
                });
        });

        if !self.facets.tags.is_empty() {
            ui.add_space(6.0);
            // Keep a long tag list from pushing the documents off the screen.
            egui::ScrollArea::vertical()
                .id_salt("corpus_tags")
                .max_height(84.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                        let all = catalog.tr("ui.corpus.all_tags");
                        if tag_chip(ui, palette, all, self.query.tag.is_none()) {
                            self.query.tag = None;
                        }
                        for tag in &self.facets.tags {
                            let is_sel = self.query.tag.as_ref() == Some(tag);
                            if tag_chip(ui, palette, tag, is_sel) {
                                self.query.tag = (!is_sel).then(|| tag.clone());
                            }
                        }
                    });
                });
        }
        refresh
    }

    /// Document cards on the left, the selected document on the right.
    fn draw_documents(
        &mut self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        catalog: &Catalog,
        docs: &[CorpusDocument],
    ) -> CorpusAction {
        let mut action = CorpusAction::None;

        let panel_h = (ui.available_height() - 8.0).max(260.0);
        ui.columns(2, |cols| {
            // Left: Clickable Document Cards
            egui::ScrollArea::vertical()
                // A new id per page starts each page at the top.
                .id_salt(("corpus_master_list", self.query.offset))
                .max_height(panel_h)
                .auto_shrink([false, false])
                .show(&mut cols[0], |ui| {
                    for doc in docs {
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
                                            let date_short =
                                                local_time(&doc.created_at, "%Y-%m-%d");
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

                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, is_sel, &doc.title)
                        });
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
                .and_then(|id| docs.iter().find(|d| d.id == id))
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
                        let ts = local_time(&doc.created_at, "%Y-%m-%d %H:%M");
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
                    // A borrowed &str can be selected and copied, but not edited.
                    let mut text_view = doc.ocr_text.as_str();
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
                    let stats_line = catalog
                        .tr("ui.corpus.stats")
                        .replace("{words}", &word_count.to_string())
                        .replace("{chars}", &char_count.to_string());
                    ui.small(egui::RichText::new(stats_line).color(palette.text_secondary));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with(count: usize) -> Result<CorpusStore, CoreError> {
        let store = CorpusStore::open_in_memory()?;
        for i in 0..count {
            store.register(
                format!("Doc {i:02}"),
                String::new(),
                "text".to_string(),
                "winrt".to_string(),
                vec![if i == 0 { "rare" } else { "common" }.to_string()],
            )?;
        }
        Ok(store)
    }

    #[test]
    fn changing_a_filter_returns_to_page_one_but_paging_does_not() -> Result<(), CoreError> {
        let store = store_with(60)?;
        let mut state = CorpusUiState::default();
        state.reload(&store)?;
        assert_eq!((state.page.documents.len(), state.page_count()), (25, 3));

        let before = state.query.clone();
        state.query.offset = 25;
        state.note_changes(&before, state.range);
        assert_eq!((state.loaded, state.query.offset), (false, 25));

        state.reload(&store)?;
        let before = state.query.clone();
        state.note_changes(&before, state.range);
        assert!(state.loaded, "no change must not reload");

        state.query.text = "doc".to_string();
        state.note_changes(&before, state.range);
        assert_eq!((state.loaded, state.query.offset), (false, 0));
        assert_eq!(state.query.sort, CorpusSort::Relevance);
        Ok(())
    }

    #[test]
    fn reload_leaves_an_empty_page_and_drops_a_vanished_tag() -> Result<(), CoreError> {
        let store = store_with(26)?;
        let mut state = CorpusUiState::default();
        state.query.offset = 25;
        state.reload(&store)?;
        assert_eq!(state.page.documents.len(), 1);

        // Deleting the only document on page two goes back to page one.
        store.delete_by_id(&state.page.documents[0].id)?;
        state.query.tag = Some("rare".to_string());
        state.reload(&store)?;
        assert_eq!(state.query.tag, None);
        assert_eq!(state.query.offset, 0);
        assert_eq!(state.page.documents.len(), 25);
        assert!(state.selected_id.is_some());
        Ok(())
    }

    #[test]
    fn date_ranges_include_today() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d);
        let today = day(12, 25).unwrap_or_default();
        assert_eq!(DateRange::Any.first_day(today), None);
        assert_eq!(DateRange::Today.first_day(today), day(12, 25));
        assert_eq!(DateRange::Week.first_day(today), day(12, 19));
        assert_eq!(DateRange::Month.first_day(today), day(11, 26));
        assert_eq!(DateRange::Year.first_day(today), day(1, 1));
    }
}
