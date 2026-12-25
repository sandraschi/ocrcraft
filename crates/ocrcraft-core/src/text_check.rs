//! Keeps the words found on a scan and the text a person corrects in step.

use std::ops::Range;

use crate::ocr_winrt::OcrWordBox;

/// Cost of leaving a typed word or a found word without a partner. Two of these cost more than
/// pairing two words that have nothing in common, so replaced words keep their place.
const GAP: f32 = 0.6;
/// Above this many comparisons (a huge page pasted over another) words are paired by position.
const MAX_CELLS: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordState {
    AsRead,
    Corrected,
    /// The word is no longer in the text.
    Removed,
}

#[derive(Debug, Clone)]
struct Token {
    text: String,
    /// Index of the word on the scan, if there is one.
    word: Option<usize>,
}

/// The words of one scan and which part of the edited text belongs to each of them.
#[derive(Debug, Clone, Default)]
pub struct CheckedText {
    words: Vec<OcrWordBox>,
    tokens: Vec<Token>,
}

impl CheckedText {
    pub fn new(text: &str, words: Vec<OcrWordBox>) -> Self {
        let mut checked = Self {
            words,
            tokens: Vec::new(),
        };
        checked.update(text);
        checked
    }

    pub fn words(&self) -> &[OcrWordBox] {
        &self.words
    }

    /// Follow a change of the text. Words outside the changed part keep their place on the scan.
    pub fn update(&mut self, text: &str) {
        let new: Vec<&str> = text.split_whitespace().collect();
        let old = &self.tokens;
        let same = |pair: &(&Token, &&str)| pair.0.text == **pair.1;
        let head = old.iter().zip(&new).take_while(same).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(new[head..].iter().rev())
            .take_while(same)
            .count();
        let (old_end, new_end) = (old.len() - tail, new.len() - tail);
        if head == old_end && head == new_end {
            return;
        }
        let changed = &new[head..new_end];
        let places: Vec<Option<usize>> = if changed.len() == old_end - head {
            old[head..old_end].iter().map(|t| t.word).collect()
        } else {
            let first = old[..head].iter().rev().find_map(|t| t.word);
            let first = first.map_or(0, |w| w + 1);
            let last = old[old_end..].iter().find_map(|t| t.word);
            let last = last.unwrap_or(self.words.len());
            pair_words(changed, &self.words[first..last])
                .into_iter()
                .map(|place| place.map(|w| w + first))
                .collect()
        };
        let tokens = changed.iter().zip(places).map(|(text, word)| Token {
            text: (*text).to_string(),
            word,
        });
        let tokens: Vec<Token> = tokens.collect();
        self.tokens.splice(head..old_end, tokens);
    }

    /// Add the words of another area of the same scan. The text must be updated afterwards.
    pub fn add_words(&mut self, words: Vec<OcrWordBox>) {
        self.words.extend(words);
    }

    pub fn states(&self) -> Vec<WordState> {
        let mut states = vec![WordState::Removed; self.words.len()];
        for token in &self.tokens {
            if let Some(word) = token.word {
                states[word] = if token.text == self.words[word].text {
                    WordState::AsRead
                } else {
                    WordState::Corrected
                };
            }
        }
        states
    }

    /// The word on the scan that belongs to a cursor position (counted in characters) in `text`.
    pub fn word_at(&self, text: &str, position: usize) -> Option<usize> {
        let index = token_ranges(text)
            .iter()
            .position(|r| (r.start..=r.end).contains(&position))?;
        self.tokens.get(index)?.word
    }

    /// Where a word of the scan stands in `text`, counted in characters.
    pub fn range_of(&self, text: &str, word: usize) -> Option<Range<usize>> {
        let index = self.tokens.iter().position(|t| t.word == Some(word))?;
        token_ranges(text).get(index).cloned()
    }

    /// The corrected words with their places, for the hidden text of a PDF. Typed words that
    /// are not on the scan are attached to the word before them.
    pub fn placed_words(&self) -> Vec<OcrWordBox> {
        let mut placed: Vec<OcrWordBox> = Vec::new();
        let mut waiting = String::new();
        for token in &self.tokens {
            if let Some(word) = token.word {
                placed.push(OcrWordBox {
                    text: std::mem::take(&mut waiting) + &token.text,
                    bbox: self.words[word].bbox,
                });
            } else if let Some(last) = placed.last_mut() {
                last.text.push(' ');
                last.text.push_str(&token.text);
            } else {
                waiting.push_str(&token.text);
                waiting.push(' ');
            }
        }
        placed
    }
}

/// Start and end of every word in `text`, counted in characters.
fn token_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = None;
    let mut count = 0;
    for (i, ch) in text.chars().enumerate() {
        match (ch.is_whitespace(), start) {
            (true, Some(s)) => {
                ranges.push(s..i);
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
        count = i + 1;
    }
    if let Some(s) = start {
        ranges.push(s..count);
    }
    ranges
}

/// 0 for equal words, 1 for words without a common beginning or end.
fn difference(a: &str, b: &str) -> f32 {
    if a == b {
        return 0.0;
    }
    let (len_a, len_b) = (a.chars().count(), b.chars().count());
    let shorter = len_a.min(len_b);
    let head = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let tail = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take(shorter - head)
        .take_while(|(x, y)| x == y)
        .count();
    1.0 - (head + tail) as f32 / len_a.max(len_b).max(1) as f32
}

/// Find the best partner for every typed word while keeping both in reading order.
fn pair_words(typed: &[&str], found: &[OcrWordBox]) -> Vec<Option<usize>> {
    let same = |pair: &(&&str, &OcrWordBox)| **pair.0 == pair.1.text;
    let head = typed.iter().zip(found).take_while(same).count();
    let mut places: Vec<Option<usize>> = (0..head).map(Some).collect();
    let (typed, found) = (&typed[head..], &found[head..]);
    let (rows, cols) = (typed.len(), found.len());
    if rows * cols > MAX_CELLS {
        places.extend((0..rows).map(|i| (i < cols).then_some(i + head)));
        return places;
    }

    let width = cols + 1;
    let mut cost = vec![0.0_f32; (rows + 1) * width];
    for (col, value) in cost.iter_mut().take(width).enumerate() {
        *value = col as f32 * GAP;
    }
    for row in 1..=rows {
        cost[row * width] = row as f32 * GAP;
        for col in 1..=cols {
            let pair = cost[(row - 1) * width + col - 1]
                + difference(typed[row - 1], &found[col - 1].text);
            let up = cost[(row - 1) * width + col] + GAP;
            let left = cost[row * width + col - 1] + GAP;
            cost[row * width + col] = pair.min(up).min(left);
        }
    }

    let mut partners = vec![None; rows];
    let (mut row, mut col) = (rows, cols);
    while row > 0 && col > 0 {
        let here = cost[row * width + col];
        let pair =
            cost[(row - 1) * width + col - 1] + difference(typed[row - 1], &found[col - 1].text);
        if here >= pair {
            partners[row - 1] = Some(col - 1 + head);
            row -= 1;
            col -= 1;
        } else if here >= cost[(row - 1) * width + col] + GAP {
            row -= 1;
        } else {
            col -= 1;
        }
    }
    places.extend(partners);
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<OcrWordBox> {
        text.split_whitespace()
            .enumerate()
            .map(|(i, word)| OcrWordBox {
                text: word.to_string(),
                bbox: [i as f32 * 10.0, 0.0, i as f32 * 10.0 + 9.0, 10.0],
            })
            .collect()
    }

    /// Text and left edge / 10 of every placed word.
    fn placed(checked: &CheckedText) -> Vec<(String, usize)> {
        let words = checked.placed_words();
        words
            .into_iter()
            .map(|w| (w.text, (w.bbox[0] / 10.0) as usize))
            .collect()
    }

    fn pairs(list: &[(&str, usize)]) -> Vec<(String, usize)> {
        list.iter().map(|(t, i)| (t.to_string(), *i)).collect()
    }

    #[test]
    fn corrections_stay_on_their_words() {
        let mut checked = CheckedText::new(
            "Dear Mr Srnith\nyour hill",
            found("Dear Mr Srnith your hill"),
        );
        checked.update("Dear Mr Smith\nyour hill");
        checked.update("Dear Mr Smith\nyour bill");
        let want = [
            ("Dear", 0),
            ("Mr", 1),
            ("Smith", 2),
            ("your", 3),
            ("bill", 4),
        ];
        assert_eq!(placed(&checked), pairs(&want));
        use WordState::{AsRead, Corrected};
        assert_eq!(
            checked.states(),
            [AsRead, AsRead, Corrected, AsRead, Corrected]
        );
    }

    #[test]
    fn a_word_typed_again_letter_by_letter_finds_its_place() {
        let mut checked = CheckedText::new("one two three", found("one two three"));
        for text in [
            "one  three",
            "one z three",
            "one zw three",
            "one zwei three",
        ] {
            checked.update(text);
        }
        assert_eq!(
            placed(&checked),
            pairs(&[("one", 0), ("zwei", 1), ("three", 2)])
        );
    }

    #[test]
    fn split_joined_added_and_removed_words_do_not_shift_the_rest() {
        let start = || {
            CheckedText::new(
                "inthe old house near town",
                found("inthe old house near town"),
            )
        };
        let mut split = start();
        split.update("in the old house near town");
        assert_eq!(placed(&split).last(), pairs(&[("town", 4)]).last());
        assert_eq!(placed(&split)[0].0, "in the");

        let mut joined = start();
        joined.update("inthe oldhouse near town");
        assert_eq!(placed(&joined)[2..], pairs(&[("near", 3), ("town", 4)]));

        let mut added = start();
        added.update("inthe very old house near town now");
        assert_eq!(placed(&added)[0], ("inthe very".to_string(), 0));
        assert_eq!(placed(&added)[4], ("town now".to_string(), 4));

        let mut removed = start();
        removed.update("inthe house near town");
        assert_eq!(removed.states()[1], WordState::Removed);
        assert_eq!(placed(&removed)[1], ("house".to_string(), 2));
    }

    #[test]
    fn a_text_from_another_reader_is_matched_to_the_scan() {
        let words = found("lnvoice N0 4711 dated 3 Mav total 12,50");
        let checked = CheckedText::new("Invoice No 4711, dated 3 May - total 12,50 EUR", words);
        let placed = placed(&checked);
        assert_eq!(placed[0], ("Invoice".to_string(), 0));
        assert!(placed.contains(&("total".to_string(), 6)), "{placed:?}");
        assert_eq!(placed.last(), pairs(&[("12,50 EUR", 7)]).last());
    }

    #[test]
    fn cursor_and_word_find_each_other_with_umlauts() {
        let text = "Gr\u{fc}\u{df}e aus\n  K\u{f6}ln";
        let checked = CheckedText::new(text, found(text));
        assert_eq!(checked.range_of(text, 2), Some(12..16));
        assert_eq!(checked.word_at(text, 12), Some(2));
        assert_eq!(checked.word_at(text, 5), Some(0));
        assert_eq!(checked.word_at(text, 10), None);
        assert_eq!(checked.range_of(text, 9), None);
    }

    #[test]
    fn text_without_places_has_none() {
        let mut checked = CheckedText::new("typed by hand", Vec::new());
        checked.update("");
        checked.update("typed again");
        assert!(checked.placed_words().is_empty() && checked.states().is_empty());
    }
}
