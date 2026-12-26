//! The three scan pages (Doc, Book, Photo): what each one asks the scanner for, and its own pages.

use ocrcraft_core::ocr_winrt::OcrWordBox;
use ocrcraft_core::page_text::{PageText, SourcePage};
use ocrcraft_core::text_check::CheckedText;
use std::path::PathBuf;

use eframe::egui;

use crate::prefs::AppPrefs;

/// One scan page in the sidebar. Each has its own pile of scanned or opened pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanDesk {
    Doc,
    Book,
    Photo,
}

/// The two sections of the Photo Scan page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoKind {
    Prints,
    Film,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ScanSettings {
    pub mode: &'static str,
    pub source: String,
    pub dpi: Option<u32>,
    pub duplex: bool,
}

impl ScanDesk {
    pub fn index(self) -> usize {
        match self {
            Self::Doc => 0,
            Self::Book => 1,
            Self::Photo => 2,
        }
    }

    /// Feeder and duplex are for loose sheets; books and photos lie on the glass.
    pub fn scan_settings(self, prefs: &AppPrefs) -> ScanSettings {
        match self {
            Self::Doc => ScanSettings {
                mode: "document",
                source: prefs.default_scan_source.clone(),
                dpi: Some(300),
                duplex: prefs.duplex,
            },
            Self::Book => ScanSettings {
                mode: "document",
                source: "flatbed".to_string(),
                dpi: Some(300),
                duplex: false,
            },
            Self::Photo => ScanSettings {
                mode: "photo",
                source: "flatbed".to_string(),
                dpi: Some(600),
                duplex: false,
            },
        }
    }

    pub fn splits_spreads(self, prefs: &AppPrefs) -> bool {
        self == Self::Book && prefs.auto_split_book_spread
    }

    pub fn reads_text(self) -> bool {
        self != Self::Photo
    }
}

pub struct PageCard {
    pub id: u64,
    pub label: String,
    pub file_path: Option<PathBuf>,
    pub selected: bool,
    pub ocr_text: String,
    /// Engine that produced `ocr_text`, if known ("auto" is a setting, not an engine).
    pub ocr_engine: Option<String>,
    /// The words found on the scan and what became of them in `ocr_text`.
    pub checked: CheckedText,
    /// What the last reading had to say, such as that no text was found.
    pub notes: Vec<String>,
    pub texture: Option<egui::TextureHandle>,
    /// The photo before it was repaired, for the before/after view.
    pub before: Option<egui::TextureHandle>,
}

impl PageCard {
    /// The image file, or the label for text-only pages opened from the depot.
    pub fn path_or_label(&self) -> String {
        self.file_path
            .as_ref()
            .map_or_else(|| self.label.clone(), |p| p.to_string_lossy().into_owned())
    }

    /// Replace the text by what an engine has read.
    pub fn set_text(&mut self, text: String, words: Vec<OcrWordBox>, engine: String) {
        self.checked = CheckedText::new(&text, words);
        self.ocr_text = text;
        self.ocr_engine = Some(engine);
    }

    /// Add what an engine has read in one area.
    pub fn add_text(&mut self, text: &str, words: Vec<OcrWordBox>, engine: String) {
        self.ocr_text = format!("{}\n\n{text}", self.ocr_text.trim_end());
        self.checked.add_words(words);
        self.text_changed();
        self.ocr_engine = Some(engine);
    }

    /// Call after every change of `ocr_text`, so the words keep their places on the scan.
    pub fn text_changed(&mut self) {
        self.checked.update(&self.ocr_text);
    }

    /// The page for a searchable PDF. Pages that were never read are read then.
    pub fn source_page(&self) -> SourcePage {
        let was_read = self.ocr_engine.is_some() || !self.ocr_text.is_empty();
        SourcePage {
            path: self.path_or_label(),
            checked: was_read.then(|| PageText {
                text: self.ocr_text.clone(),
                words: self.checked.placed_words(),
            }),
        }
    }
}

/// The pages of one scan page, in reading order.
#[derive(Default)]
pub struct PagePile {
    pub pages: Vec<PageCard>,
    pub active_idx: usize,
    pub drag_source_idx: Option<usize>,
}

impl PagePile {
    pub fn active(&self) -> Option<&PageCard> {
        self.pages.get(self.active_idx)
    }

    pub fn active_mut(&mut self) -> Option<&mut PageCard> {
        self.pages.get_mut(self.active_idx)
    }

    pub fn push(&mut self, card: PageCard) {
        self.pages.push(card);
        self.active_idx = self.pages.len() - 1;
    }

    /// Put `cards` where the active page was and show the first of them.
    pub fn replace_active(&mut self, cards: Vec<PageCard>) {
        if self.active_idx < self.pages.len() {
            self.pages.splice(self.active_idx..=self.active_idx, cards);
        }
    }

    pub fn remove_selected(&mut self) {
        self.pages.retain(|p| !p.selected);
        self.active_idx = self.active_idx.min(self.pages.len().saturating_sub(1));
    }

    pub fn move_page(&mut self, from: usize, to: usize) {
        if from < self.pages.len() && to < self.pages.len() {
            let item = self.pages.remove(from);
            self.pages.insert(to, item);
            self.active_idx = to;
        }
    }

    /// Selected pages, or all of them when none is selected.
    pub fn selected_or_all(&self) -> Vec<&PageCard> {
        let any_selected = self.pages.iter().any(|p| p.selected);
        self.pages
            .iter()
            .filter(|p| p.selected || !any_selected)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: u64) -> PageCard {
        PageCard {
            id,
            label: format!("page {id}"),
            file_path: None,
            selected: false,
            ocr_text: String::new(),
            ocr_engine: None,
            checked: CheckedText::default(),
            notes: Vec::new(),
            texture: None,
            before: None,
        }
    }

    fn ids(pile: &PagePile) -> Vec<u64> {
        pile.pages.iter().map(|p| p.id).collect()
    }

    #[test]
    fn only_books_are_split_and_only_documents_use_the_feeder() {
        let prefs = AppPrefs {
            auto_split_book_spread: true,
            default_scan_source: "feeder".to_string(),
            duplex: true,
            ..AppPrefs::default()
        };
        assert!(!ScanDesk::Doc.splits_spreads(&prefs));
        assert!(ScanDesk::Book.splits_spreads(&prefs));
        assert!(!ScanDesk::Photo.splits_spreads(&prefs));

        let doc = ScanDesk::Doc.scan_settings(&prefs);
        assert_eq!((doc.source.as_str(), doc.duplex), ("feeder", true));
        for (desk, mode, dpi) in [
            (ScanDesk::Book, "document", 300),
            (ScanDesk::Photo, "photo", 600),
        ] {
            let s = desk.scan_settings(&prefs);
            assert_eq!((s.mode, s.dpi), (mode, Some(dpi)));
            assert_eq!((s.source.as_str(), s.duplex), ("flatbed", false));
        }
    }

    #[test]
    fn split_pages_take_the_place_of_the_spread() {
        let mut pile = PagePile::default();
        for id in 1..=3 {
            pile.push(card(id));
        }
        pile.active_idx = 1;
        pile.replace_active(vec![card(10), card(11)]);
        assert_eq!(ids(&pile), [1, 10, 11, 3]);
        assert_eq!(pile.active().map(|p| p.id), Some(10));
    }

    #[test]
    fn removing_and_moving_keep_a_valid_active_page() {
        let mut pile = PagePile::default();
        for id in 1..=3 {
            pile.push(card(id));
        }
        pile.move_page(2, 0);
        assert_eq!((ids(&pile), pile.active_idx), (vec![3, 1, 2], 0));
        assert_eq!(pile.selected_or_all().len(), 3);

        pile.active_idx = 2;
        pile.pages[2].selected = true;
        assert_eq!(pile.selected_or_all().len(), 1);
        pile.remove_selected();
        assert_eq!((ids(&pile), pile.active_idx), (vec![3, 1], 1));

        for p in &mut pile.pages {
            p.selected = true;
        }
        pile.remove_selected();
        assert!(pile.active().is_none());
        pile.replace_active(vec![card(9)]);
        assert!(pile.pages.is_empty());
    }
}
