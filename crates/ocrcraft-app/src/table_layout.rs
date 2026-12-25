//! Lines up the cells of table rows in the text field. The text itself is not changed: cells
//! are separated by tabs, and only the space in front of a cell grows.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};

/// A piece of the text and the space in front of it.
type Piece = (Range<usize>, f32);

fn style(ui: &egui::Ui) -> (egui::FontId, egui::Color32) {
    let visuals = ui.visuals();
    let inactive = visuals.widgets.inactive.text_color();
    (
        egui::TextStyle::Body.resolve(ui.style()),
        visuals.override_text_color.unwrap_or(inactive),
    )
}

fn measure(ui: &egui::Ui, text: &str) -> (Vec<Piece>, f32) {
    let (font, color) = style(ui);
    ui.fonts_mut(|fonts| {
        let mut width = |part: &str| {
            let galley = fonts.layout_no_wrap(part.to_string(), font.clone(), color);
            galley.size().x
        };
        // Trailing white space may be left out of a width, so measure up to a mark.
        let mark = width("|");
        cells(text, |part| width(&format!("{part}|")) - mark)
    })
}

/// Width of the widest table in the text, 0 without a table.
pub fn table_width(ui: &egui::Ui, text: &str) -> f32 {
    measure(ui, text).1
}

/// Layout for a multiline text field.
pub fn layout(ui: &egui::Ui, text: &str, wrap_width: f32) -> Arc<egui::Galley> {
    let (sections, widest) = measure(ui, text);
    // Rounding must not wrap the widest row.
    let wrap_width = wrap_width.max(widest + 2.0);
    let (font, color) = style(ui);
    let extra = ui.spacing().extra_text_line_spacing;
    ui.fonts_mut(|fonts| {
        let format = TextFormat {
            line_height: Some(fonts.row_height(&font) + extra),
            ..TextFormat::simple(font.clone(), color)
        };
        let mut job = LayoutJob::simple(text.to_string(), font.clone(), color, wrap_width);
        job.keep_trailing_whitespace = true;
        if !sections.is_empty() {
            let section = |(range, leading_space): Piece| LayoutSection {
                leading_space,
                byte_range: ByteIndex(range.start)..ByteIndex(range.end),
                format: format.clone(),
            };
            job.sections = sections.into_iter().map(section).collect();
        }
        fonts.layout_job(job)
    })
}

/// Cut the text into pieces and find the widest table. No pieces if there is no table.
fn cells(text: &str, mut width: impl FnMut(&str) -> f32) -> (Vec<Piece>, f32) {
    if !text.contains('\t') {
        return (Vec::new(), 0.0);
    }
    let mut lines: Vec<Range<usize>> = Vec::new();
    for line in text.split_inclusive('\n') {
        let start = lines.last().map_or(0, |l| l.end);
        lines.push(start..start + line.len());
    }
    let has_cells = |line: &Range<usize>| text[line.clone()].contains('\t');

    let mut out = Vec::new();
    let mut widest = 0.0_f32;
    let mut i = 0;
    while i < lines.len() {
        if !has_cells(&lines[i]) {
            out.push((lines[i].clone(), 0.0));
            i += 1;
            continue;
        }
        // Widths of the cells of each row, with the tab behind them.
        let mut rows: Vec<Vec<(Range<usize>, f32)>> = Vec::new();
        let mut starts: Vec<f32> = vec![0.0];
        while i < lines.len() {
            let more = lines[i + 1..].first().is_some_and(has_cells);
            let line = lines[i].clone();
            if !has_cells(&line) {
                // A second line of a description does not end the table.
                let content = text[line.clone()].trim_end();
                let first = starts.get(1).copied().unwrap_or(0.0);
                if !more || content.is_empty() || width(content) > first {
                    break;
                }
                rows.push(vec![(line, 0.0)]);
                i += 1;
                continue;
            }
            let mut at = line.start;
            let mut row = Vec::new();
            for cell in text[line].split_inclusive('\t') {
                let size = width(cell.trim_end_matches('\n'));
                row.push((at..at + cell.len(), size));
                at += cell.len();
            }
            starts.resize(starts.len().max(row.len() + 1), 0.0);
            rows.push(row);
            widen(&mut starts, &rows);
            i += 1;
        }
        widest = starts.iter().copied().fold(widest, f32::max);
        for row in rows {
            let mut x = 0.0;
            for (column, (range, size)) in row.into_iter().enumerate() {
                out.push((range, (starts[column] - x).max(0.0)));
                x = starts[column] + size;
            }
        }
    }
    (out, widest)
}

/// Start every column behind the widest cell of the column before it.
fn widen(starts: &mut [f32], rows: &[Vec<(Range<usize>, f32)>]) {
    for column in 1..starts.len() {
        let sizes = rows.iter().filter_map(|r| r.get(column - 1)).map(|c| c.1);
        let widest = sizes.fold(0.0, f32::max);
        starts[column] = starts[column].max(starts[column - 1] + widest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every letter is 1 wide, a tab 2. Returns where each cell starts.
    fn starts(text: &str) -> Vec<Vec<(String, f32)>> {
        let width = |s: &str| s.chars().map(|c| if c == '\t' { 2.0 } else { 1.0 }).sum();
        let (pieces, _) = cells(text, width);
        let all: String = pieces.iter().map(|(r, _)| &text[r.clone()]).collect();
        assert_eq!(all, if pieces.is_empty() { "" } else { text });
        let mut lines = vec![Vec::new()];
        let mut x = 0.0;
        for (range, space) in pieces {
            let piece = &text[range];
            if let Some(line) = lines.last_mut() {
                line.push((piece.trim().to_string(), x + space));
            }
            x += space + width(piece.trim_end_matches('\n'));
            if piece.ends_with('\n') {
                lines.push(Vec::new());
                x = 0.0;
            }
        }
        lines
    }

    fn at(line: &[(String, f32)]) -> Vec<f32> {
        line.iter().map(|c| c.1).collect()
    }

    #[test]
    fn cells_stand_below_each_other() {
        let text = "Hello, a long first line\nItem\tQty\tPrice\nChair, oak\t3\t35,00\nand a rug\nLamp\t\t5,00\n\t\tSum\nBye";
        let lines = starts(text);
        for row in [1, 2, 4, 5] {
            assert_eq!(at(&lines[row]), [0.0, 12.0, 17.0], "{lines:?}");
        }
        for row in [0, 3, 6] {
            assert_eq!(at(&lines[row]), [0.0]);
        }
    }

    #[test]
    fn a_longer_line_between_two_tables_separates_them() {
        let lines = starts("a\tb\na line in between\nlonger\tc\n");
        assert_eq!((at(&lines[0])[1], at(&lines[2])[1]), (3.0, 8.0));
    }

    #[test]
    fn the_widest_table_counts_and_plain_text_stays_as_it_is() {
        let width = |s: &str| s.len() as f32;
        let text = "a\tb\n\nlonger\tcell\na very very long line without cells";
        assert_eq!(cells(text, width).1, 11.0);
        assert_eq!(cells("no table\nhere", width), (Vec::new(), 0.0));
    }

    #[test]
    fn real_letters_line_up() {
        let ctx = egui::Context::default();
        let text = "Garden Chair, oak\t3\t35,00\nTable\t1\t249,90\n\t\tNet\t1";
        let mut found: Vec<Vec<f32>> = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = layout(ui, text, 600.0);
            assert_eq!(galley.text(), text);
            let after_tab = |row: &egui::epaint::text::PlacedRow| {
                let pairs = row.glyphs.windows(2);
                let cells = pairs.filter(|g| g[0].chr == '\t' && g[1].chr != '\t');
                cells.map(|g| g[1].pos.x).collect()
            };
            found = galley.rows.iter().map(after_tab).collect();
        });
        output.textures_delta.clear();
        let same = |a: f32, b: f32| (a - b).abs() < 1.0;
        assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        assert!(same(found[0][0], found[1][0]), "{found:?}");
        assert!(same(found[0][1], found[1][1]), "{found:?}");
        assert!(same(found[0][1], found[2][0]), "{found:?}");
    }
}
