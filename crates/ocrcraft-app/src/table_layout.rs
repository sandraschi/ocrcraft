//! Lines up the cells of table rows in the text field. The text itself is not changed: cells
//! are separated by tabs, and only the space in front of a cell grows. Numbers stand with their
//! decimal commas below each other, and headings end where the numbers below them end.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};

/// A piece of the text and the space in front of it.
type Piece = (Range<usize>, f32);

/// A cell with the tab behind it.
struct Cell {
    range: Range<usize>,
    size: f32,
    /// Width without the tab.
    content: f32,
    has_digits: bool,
    /// Width up to the decimal comma, if the cell is a number.
    whole: Option<f32>,
}

/// Where the cells of a column stand.
struct Column {
    start: f32,
    /// Distance from the start to the decimal comma.
    whole: f32,
    /// Distance from the start to the end of the widest number or heading.
    right: f32,
}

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
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut first = 0.0_f32;
        while i < lines.len() {
            let more = lines[i + 1..].first().is_some_and(has_cells);
            let line = lines[i].clone();
            if !has_cells(&line) {
                // A second line of a description does not end the table.
                let content = text[line.clone()].trim_end();
                if !more || content.is_empty() || width(content) > first {
                    break;
                }
                rows.push(vec![Cell {
                    range: line,
                    size: 0.0,
                    content: 0.0,
                    has_digits: false,
                    whole: None,
                }]);
                i += 1;
                continue;
            }
            let mut at = line.start;
            let mut row: Vec<Cell> = Vec::new();
            for cell in text[line].split_inclusive('\t') {
                row.push(Cell {
                    range: at..at + cell.len(),
                    size: width(cell.trim_end_matches('\n')),
                    content: width(cell.trim_end()),
                    has_digits: cell.contains(|c: char| c.is_ascii_digit()),
                    whole: decimal_place(cell).map(|end| width(&cell[..end])),
                });
                at += cell.len();
            }
            first = row.first().map_or(first, |cell| first.max(cell.size));
            rows.push(row);
            i += 1;
        }
        let headings = heading_rows(&rows);
        let (columns, end) = columns(&rows, headings);
        widest = widest.max(end);
        for (index, row) in rows.into_iter().enumerate() {
            let mut x = 0.0;
            for (cell, column) in row.into_iter().zip(&columns) {
                let start = column.start + column.shift(&cell, index < headings);
                out.push((cell.range, (start - x).max(0.0)));
                x = start + cell.size;
            }
        }
    }
    (out, widest)
}

/// How many rows at the top are headings: rows of words with a table of numbers below them.
fn heading_rows(rows: &[Vec<Cell>]) -> usize {
    let is_number = |cell: &&Cell| cell.whole.is_some();
    if rows.iter().flatten().filter(is_number).count() < 2 {
        return 0;
    }
    let words = |row: &&Vec<Cell>| !row.iter().any(|cell| cell.has_digits);
    rows.iter().take_while(words).count()
}

/// The columns and where the last one ends. Each starts behind the widest cell before it.
fn columns(rows: &[Vec<Cell>], headings: usize) -> (Vec<Column>, f32) {
    let mut columns = Vec::new();
    let mut start = 0.0;
    for index in 0..rows.iter().map(Vec::len).max().unwrap_or(0) {
        let cells = || rows.iter().filter_map(|row| row.get(index));
        let whole = cells().filter_map(|c| c.whole).fold(0.0, f32::max);
        let ends = cells().filter_map(|c| c.whole.map(|w| whole - w + c.content));
        let mut column = Column {
            start,
            whole,
            right: ends.fold(0.0, f32::max),
        };
        if column.right > 0.0 {
            // A heading wider than the numbers moves them to the right.
            let titles = rows[..headings].iter().filter_map(|row| row.get(index));
            let words = titles.map(|c| c.content);
            let wider = words.fold(column.right, f32::max) - column.right;
            column.whole += wider;
            column.right += wider;
        }
        let row_cells = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, r.get(index)?)));
        let sizes = row_cells.map(|(i, c)| column.shift(c, i < headings) + c.size);
        start += sizes.fold(0.0, f32::max);
        columns.push(column);
    }
    (columns, start)
}

impl Column {
    /// Space in front of a cell that brings it to its place in the column.
    fn shift(&self, cell: &Cell, heading: bool) -> f32 {
        match cell.whole {
            Some(whole) => self.whole - whole,
            None if heading => (self.right - cell.content).max(0.0),
            None => 0.0,
        }
    }
}

/// Where the decimal comma or point of a number is, or where its digits end if it has none.
/// Nothing for other texts, such as dates and invoice numbers.
fn decimal_place(cell: &str) -> Option<usize> {
    let is_digit = |c: char| c.is_ascii_digit();
    let start = cell.find(is_digit)?;
    let end = cell.rfind(is_digit)? + 1;
    let is_unit = |part: &str| {
        let part = part.trim_matches(|c: char| c.is_whitespace() || "+-(),".contains(c));
        let units = [
            "", "%", "$", "\u{20ac}", "\u{a3}", "EUR", "USD", "GBP", "CHF",
        ];
        units.contains(&part)
    };
    if !is_unit(&cell[..start]) || !is_unit(&cell[end..]) {
        return None;
    }

    let number = &cell[start..end];
    let groups: Vec<&str> = number.split(|c: char| !is_digit(c)).collect();
    let marks: Vec<char> = number.chars().filter(|c| !is_digit(*c)).collect();
    let (Some(first), Some(last), Some(mark)) = (groups.first(), groups.last(), marks.last())
    else {
        return Some(end);
    };
    let thousands = &marks[..marks.len() - 1];
    let known = marks.iter().all(|c| ".,' \u{a0}\u{2019}".contains(*c));
    let same = thousands.windows(2).all(|m| m[0] == m[1]);
    let grouped = groups[1..groups.len() - 1].iter().all(|g| g.len() == 3);
    let short = first.len() <= 3;
    if !known || !same || !grouped || last.is_empty() || (!thousands.is_empty() && !short) {
        return None;
    }
    // "1.234" is a thousand, "0.125" and "1,234.567" are not.
    let whole = last.len() == 3 && short && *first != "0";
    if thousands.first().map_or(whole, |m| m == mark) {
        return (last.len() == 3).then_some(end);
    }
    ".,".contains(*mark).then(|| end - last.len() - 1)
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
        assert_eq!(at(&lines[1]), [0.0, 12.0, 17.0], "{lines:?}");
        assert_eq!(at(&lines[2]), [0.0, 14.0, 17.0], "end of the heading");
        assert_eq!(at(&lines[5]), [0.0, 12.0, 17.0], "{lines:?}");
        assert_eq!(at(&lines[4]), [0.0, 12.0, 18.0], "one digit less");
        for row in [0, 3, 6] {
            assert_eq!(at(&lines[row]), [0.0]);
        }
    }

    #[test]
    fn numbers_stand_with_their_commas_below_each_other() {
        let lines = starts("A\tPrice\tB\nx\t1.234,50\ty\nx\t7\ty\nx\t-0,125\ty\nx\t03.03.2026\ty");
        let prices: Vec<f32> = lines.iter().map(|line| at(line)[1]).collect();
        assert_eq!(prices, [7.0, 3.0, 7.0, 6.0, 3.0]);
        assert!(lines.iter().all(|line| at(line)[2] == 15.0), "{lines:?}");
    }

    #[test]
    fn headings_end_where_their_numbers_end() {
        let ends = |line: &[(String, f32)]| -> Vec<f32> {
            line.iter().map(|c| c.1 + c.0.len() as f32).collect()
        };
        let lines = starts("Item\tNet\tAmount\nx\t1.234,50\t5,00\ny\t7,00\t12,50\n\tTotal\t17,50");
        for row in [0, 1, 2] {
            assert_eq!(ends(&lines[row])[1..], [14.0, 22.0], "{lines:?}");
        }
        assert_eq!(at(&lines[0])[0], 0.0, "words below: stays on the left");
        assert_eq!(at(&lines[3])[1], 6.0, "not a heading: stays on the left");
    }

    #[test]
    fn a_heading_row_may_have_fewer_cells() {
        let lines = starts("Item\tQty\nx\t1\ta long remark\ny\t2\t5,00");
        assert_eq!(at(&lines[1])[2], at(&lines[2])[2], "{lines:?}");
    }

    #[test]
    fn words_above_a_single_number_are_no_headings() {
        let lines = starts("Firm\tContact\tTheo\nStreet\tCustomer\t1234567");
        assert_eq!(at(&lines[0]), at(&lines[1]));
    }

    #[test]
    fn numbers_are_told_from_other_texts() {
        let whole = |cell: &'static str| decimal_place(cell).map(|end| &cell[..end]);
        for (cell, expected) in [
            ("35,00", "35"),
            ("35.0\t", "35"),
            ("12\n", "12"),
            ("1.234,50", "1.234"),
            ("1,234,567.891", "1,234,567"),
            ("1 234,5", "1 234"),
            ("1.234", "1.234"),
            ("0.125", "0"),
            ("2024,5", "2024"),
            ("EUR 1.000,--", "EUR 1.000"),
            ("-5,5 %", "-5"),
            ("9,90 \u{20ac}", "9"),
        ] {
            assert_eq!(whole(cell), Some(expected), "{cell}");
        }
        for cell in [
            "",
            "Price",
            "03.03.2026",
            "2026-0417",
            "10:30",
            "20 0/0",
            "VAT 20 %",
            "3 pcs",
            "1 2",
            "1,,5",
            "1.2.3",
        ] {
            assert_eq!(whole(cell), None, "{cell}");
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
        let mut commas: Vec<f32> = Vec::new();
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
            let tail = galley
                .rows
                .iter()
                .flat_map(|r| r.glyphs.iter().rev().take(3));
            commas = tail.filter(|g| g.chr == ',').map(|g| g.pos.x).collect();
        });
        output.textures_delta.clear();
        let same = |a: f32, b: f32| (a - b).abs() < 1.0;
        assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        assert!(same(found[0][0], found[1][0]), "{found:?}");
        assert!(same(found[1][1], found[2][0]), "{found:?}");
        assert!(found[0][1] > found[1][1] + 3.0, "{found:?}");
        assert_eq!(commas.len(), 2);
        assert!(same(commas[0], commas[1]), "{commas:?}");
    }
}
