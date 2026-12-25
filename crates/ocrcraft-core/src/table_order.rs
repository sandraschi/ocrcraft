//! Puts invoices and price lists back into rows.
//!
//! Windows OCR returns lines of text, but often breaks a table row at its wide gaps and lists the
//! pieces out of order. Only blocks that look like a table with numbers are changed; all other
//! lines, such as text printed in columns, stay in the order the reader gave.

use std::collections::BTreeSet;

use crate::ocr_winrt::OcrWordBox;

/// A gap this many line heights wide separates two cells.
const CELL_GAP: f32 = 1.5;
/// Rows of one table are at most this many line heights apart.
const MAX_ROW_STEP: f32 = 6.0;
/// Rows of words that directly touch a table are at most this many line heights away.
const MAX_EDGE_STEP: f32 = 3.5;
/// Rows of words that may be added at each end, such as the column titles.
const MAX_EDGE: usize = 2;
/// Rows without numbers that may stand between two rows with numbers.
const MAX_BETWEEN: usize = 2;
/// Two cells with this many words in one row are text in columns, not a table.
const LONG_CELL: usize = 5;

#[derive(Debug, Clone)]
pub struct ReadLine {
    pub text: String,
    pub words: Vec<OcrWordBox>,
}

struct Cell {
    text: String,
    left: f32,
    right: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Several cells, at least one of them a number.
    Numbers,
    Cells,
    Single,
}

struct Row {
    center: f32,
    /// Indices of the lines in this row, from left to right.
    lines: Vec<usize>,
    cells: Vec<Cell>,
    kind: Kind,
}

/// Text and words in reading order. The cells of a table row are separated by tabs.
pub fn arrange(lines: &[ReadLine]) -> (String, Vec<OcrWordBox>) {
    let rows = find_rows(lines);
    let mut out: Vec<String> = Vec::new();
    let mut words: Vec<OcrWordBox> = Vec::new();
    let mut tables = find_tables(&rows);
    let mut done: BTreeSet<usize> = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        if done.contains(&i) {
            continue;
        }
        let holds =
            |t: &std::ops::Range<usize>| rows[t.clone()].iter().any(|r| r.lines.contains(&i));
        let Some(at) = tables.iter().position(holds) else {
            out.push(line.text.clone());
            words.extend(line.words.iter().cloned());
            continue;
        };
        let table = &rows[tables.remove(at)];
        out.extend(table_text(table));
        for &l in table.iter().flat_map(|r| &r.lines) {
            done.insert(l);
            words.extend(lines[l].words.iter().cloned());
        }
    }
    (out.join("\n"), words)
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

fn middle(word: &OcrWordBox) -> (f32, f32) {
    let [x0, y0, x1, y1] = word.bbox;
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

/// How much the lines rise or fall per pixel, as paper rarely lies straight. Long lines count
/// most, because letters like "g" and "p" fake a slope in short ones.
fn tilt(lines: &[ReadLine], height: f32) -> f32 {
    let (mut rise, mut run) = (0.0, 0.0);
    for line in lines {
        let points: Vec<(f32, f32)> = line.words.iter().map(middle).collect();
        let count = points.len().max(1) as f32;
        let x = points.iter().map(|p| p.0).sum::<f32>() / count;
        let y = points.iter().map(|p| p.1).sum::<f32>() / count;
        rise += points.iter().map(|p| (p.0 - x) * (p.1 - y)).sum::<f32>();
        run += points.iter().map(|p| (p.0 - x) * (p.0 - x)).sum::<f32>();
    }
    // Without a line of some length the slope would be a guess.
    if run < (8.0 * height).powi(2) {
        return 0.0;
    }
    rise / run
}

fn find_rows(lines: &[ReadLine]) -> Vec<Row> {
    let heights = lines.iter().flat_map(|l| &l.words);
    let heights = heights.map(|w| w.bbox[3] - w.bbox[1]).collect();
    let Some(height) = median(heights).filter(|h| *h > 0.0) else {
        return Vec::new();
    };
    let tilt = tilt(lines, height);
    let mut placed: Vec<(f32, usize)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let straight = line.words.iter().map(|w| {
            let (x, _) = middle(w);
            (w.bbox[1] - tilt * x, w.bbox[3] - tilt * x)
        });
        let top = straight.clone().map(|y| y.0).reduce(f32::min);
        let bottom = straight.map(|y| y.1).reduce(f32::max);
        if let (Some(top), Some(bottom)) = (top, bottom) {
            placed.push(((top + bottom) / 2.0 / height, i));
        }
    }
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut groups: Vec<(f32, Vec<usize>)> = Vec::new();
    for (center, line) in placed {
        match groups.last_mut() {
            Some((mean, members)) if center - *mean < 0.5 => {
                let count = members.len() as f32;
                *mean = (*mean * count + center) / (count + 1.0);
                members.push(line);
            }
            _ => groups.push((center, vec![line])),
        }
    }
    groups
        .into_iter()
        .map(|(center, mut members)| {
            let left = |i: &usize| lines[*i].words.first().map_or(0.0, |w| w.bbox[0]);
            members.sort_by(|a, b| left(a).total_cmp(&left(b)));
            let cells = cells_of(&members, lines, height * CELL_GAP);
            Row {
                center,
                lines: members,
                kind: kind_of(&cells),
                cells,
            }
        })
        .collect()
}

fn cells_of(members: &[usize], lines: &[ReadLine], gap: f32) -> Vec<Cell> {
    let mut cells: Vec<Cell> = Vec::new();
    for word in members.iter().flat_map(|&i| &lines[i].words) {
        let [left, _, right, _] = word.bbox;
        match cells.last_mut() {
            Some(cell) if left - cell.right < gap => {
                cell.text.push(' ');
                cell.text.push_str(&word.text);
                cell.right = cell.right.max(right);
            }
            _ => cells.push(Cell {
                text: word.text.clone(),
                left,
                right,
            }),
        }
    }
    cells
}

/// "105,00", "3", "12.50 EUR" or "19 %", but not "1010 Vienna".
fn is_number(text: &str) -> bool {
    let digits = text.chars().filter(|c| c.is_numeric()).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    digits > 0 && digits >= letters
}

fn is_long(cell: &Cell) -> bool {
    cell.text.split_whitespace().count() >= LONG_CELL
}

fn kind_of(cells: &[Cell]) -> Kind {
    if cells.len() < 2 {
        return Kind::Single;
    }
    if cells.iter().any(|c| is_number(&c.text)) && cells.iter().filter(|c| is_long(c)).count() < 2 {
        Kind::Numbers
    } else {
        Kind::Cells
    }
}

fn find_tables(rows: &[Row]) -> Vec<std::ops::Range<usize>> {
    let near = |a: usize, b: usize| rows[b].center - rows[a].center <= MAX_ROW_STEP;
    let mut tables = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind != Kind::Numbers {
            i += 1;
            continue;
        }
        let (mut start, mut last) = (i, i);
        for (next, row) in rows.iter().enumerate().skip(i + 1) {
            if !near(next - 1, next) || next - last > MAX_BETWEEN + 1 {
                break;
            }
            if row.kind == Kind::Numbers {
                last = next;
            }
        }
        i = last + 1;
        let count = |kind| rows[start..=last].iter().filter(|r| r.kind == kind).count();
        if count(Kind::Numbers) < 2 || count(Kind::Cells) >= count(Kind::Numbers) {
            continue;
        }
        // Column titles, and rows such as "Customer: Theo Example" at the edge of the table.
        let edge = |a: usize, b: usize, row: &Row| {
            row.kind == Kind::Cells
                && !row.cells.iter().any(is_long)
                && rows[b].center - rows[a].center <= MAX_EDGE_STEP
        };
        let free = tables
            .last()
            .map_or(0, |t: &std::ops::Range<usize>| t.end)
            .max(start.saturating_sub(MAX_EDGE));
        while start > free && edge(start - 1, start, &rows[start - 1]) {
            start -= 1;
        }
        let end = (last + MAX_EDGE).min(rows.len() - 1);
        while last < end && edge(last, last + 1, &rows[last + 1]) {
            last += 1;
        }
        i = last + 1;
        tables.push(start..last + 1);
    }
    tables
}

/// Left and right edge, and the rows that have a cell there.
type Span = (f32, f32, BTreeSet<usize>);

/// The column of every cell, or `None` if the cells do not line up.
fn columns(rows: &[Row]) -> Option<Vec<Vec<usize>>> {
    let several = || rows.iter().enumerate().filter(|(_, r)| r.cells.len() > 1);
    let mut spans: Vec<Span> = several()
        .flat_map(|(i, r)| r.cells.iter().map(move |c| (c.left, c.right, [i].into())))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let merge = |spans: Vec<Span>, joins: fn(&Span, &Span) -> bool| {
        let mut merged: Vec<Span> = Vec::new();
        for span in spans {
            match merged.last_mut() {
                Some(column) if joins(column, &span) => {
                    column.1 = column.1.max(span.1);
                    column.2.extend(span.2);
                }
                _ => merged.push(span),
            }
        }
        merged
    };
    let merged = merge(spans, |column, next| next.0 < column.1);
    // A title may stand beside its numbers: then no row has a cell in both.
    let merged = merge(merged, |column, next| column.2.is_disjoint(&next.2));
    let place = |c: &Cell| merged.iter().rposition(|m| m.0 <= c.left);
    let found: Option<Vec<Vec<usize>>> = rows
        .iter()
        .map(|r| {
            if r.cells.len() < 2 {
                return Some(vec![0; r.cells.len()]);
            }
            r.cells.iter().map(place).collect()
        })
        .collect();
    found.filter(|rows| rows.iter().all(|r| r.windows(2).all(|w| w[0] < w[1])))
}

fn table_text(rows: &[Row]) -> Vec<String> {
    let places = columns(rows);
    let line = |(i, row): (usize, &Row)| {
        let mut text = String::new();
        let mut at = 0;
        for (k, cell) in row.cells.iter().enumerate() {
            let column = places.as_ref().map_or(k, |p| p[i][k]);
            text.push_str(&"\t".repeat(column - at));
            text.push_str(&cell.text);
            at = column;
        }
        text
    };
    rows.iter().enumerate().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line with words 20 pixels high; every letter is 10 pixels wide.
    fn line(x: f32, y: f32, text: &str) -> ReadLine {
        let mut left = x;
        let words = text.split(' ').map(|word| {
            let right = left + 10.0 * word.chars().count() as f32;
            let bbox = [left, y, right, y + 20.0];
            left = right + 8.0;
            OcrWordBox {
                text: word.to_string(),
                bbox,
            }
        });
        ReadLine {
            words: words.collect(),
            text: text.to_string(),
        }
    }

    fn text(lines: &[ReadLine]) -> String {
        let (text, words) = arrange(lines);
        let in_text: Vec<&str> = text.split_whitespace().collect();
        let in_words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(in_text, in_words);
        text
    }

    fn invoice() -> Vec<ReadLine> {
        vec![
            line(100.0, 0.0, "Please pay within ten days."),
            line(100.0, 100.0, "Item"),
            line(100.0, 140.0, "Garden chair"),
            line(100.0, 180.0, "Shipping"),
            line(400.0, 100.0, "Pieces"),
            line(440.0, 140.0, "3"),
            line(700.0, 140.0, "105,00"),
            line(690.0, 100.0, "Price"),
            line(710.0, 180.0, "23,50"),
            line(900.0, 100.0, "Amount"),
            line(900.0, 140.0, "315,00"),
            line(910.0, 180.0, "23,50"),
            line(630.0, 220.0, "Net"),
            line(670.0, 220.0, "sum"),
            line(900.0, 220.0, "128,50"),
            line(100.0, 300.0, "With kind regards"),
        ]
    }

    #[test]
    fn an_invoice_is_read_row_by_row() {
        let want = "Please pay within ten days.\n\
                    Item\tPieces\tPrice\tAmount\n\
                    Garden chair\t3\t105,00\t315,00\n\
                    Shipping\t\t23,50\t23,50\n\
                    \t\tNet sum\t128,50\n\
                    With kind regards";
        assert_eq!(text(&invoice()), want);
    }

    #[test]
    fn rows_are_found_on_a_tilted_page() {
        let straight = text(&invoice());
        let mut lines = invoice();
        for (i, words) in ["one two three four five", "a much longer line of text"]
            .iter()
            .enumerate()
        {
            lines.push(line(100.0, 400.0 + 40.0 * i as f32, words));
        }
        for word in lines.iter_mut().flat_map(|l| &mut l.words) {
            let fall = (word.bbox[0] + word.bbox[2]) / 2.0 * 0.03;
            word.bbox[1] += fall;
            word.bbox[3] += fall;
        }
        assert!(text(&lines).starts_with(&straight));
    }

    #[test]
    fn text_in_columns_and_addresses_side_by_side_stay_as_read() {
        let mut lines = Vec::new();
        for (x, words) in [
            (0.0, "the old house stood near the town"),
            (600.0, "in 1945 they left it and went"),
        ] {
            for row in 0..6 {
                lines.push(line(x, 40.0 * row as f32, words));
            }
        }
        lines.push(line(0.0, 400.0, "Muster Ltd"));
        lines.push(line(0.0, 440.0, "1010 Vienna"));
        lines.push(line(600.0, 400.0, "Sample Ltd"));
        lines.push(line(600.0, 440.0, "8010 Graz"));
        let as_read: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text(&lines), as_read.join("\n"));
    }

    #[test]
    fn a_line_with_wide_gaps_is_split_and_a_second_description_line_stays_in_place() {
        let mut first = line(100.0, 0.0, "Lamp");
        first.words.extend(line(600.0, 0.0, "40,00").words);
        let lines = [
            first,
            line(100.0, 80.0, "Table"),
            line(600.0, 80.0, "90,00"),
            line(100.0, 40.0, "with a green shade"),
        ];
        assert_eq!(
            text(&lines),
            "Lamp\t40,00\nwith a green shade\nTable\t90,00"
        );
    }

    #[test]
    fn letters_with_tails_do_not_fake_a_tilt() {
        let mut lines = Vec::new();
        for row in 0..5 {
            let y = 40.0 * row as f32;
            let mut item = line(0.0, y, "Oak and big jug");
            if let Some(word) = item.words.last_mut() {
                word.bbox[1] += 5.0;
                word.bbox[3] += 5.0;
            }
            lines.push(item);
        }
        lines.push(line(
            0.0,
            300.0,
            "a long and level line of text that shows how the page lies",
        ));
        for row in 0..5 {
            lines.push(line(1300.0, 40.0 * row as f32, "9,90"));
        }
        let rows = "Oak and big jug\t9,90\n".repeat(5);
        assert!(text(&lines).starts_with(&rows));
    }

    #[test]
    fn rows_of_words_at_the_edge_belong_to_the_table() {
        let mut lines = vec![
            line(0.0, 0.0, "Date"),
            line(0.0, 40.0, "Number"),
            line(0.0, 80.0, "Customer"),
            line(300.0, 0.0, "03.03.2026"),
            line(300.0, 40.0, "4711"),
            line(300.0, 80.0, "Theo Example"),
        ];
        let want = "Date\t03.03.2026\nNumber\t4711\nCustomer\tTheo Example";
        assert_eq!(text(&lines), want);
        lines.rotate_left(3);
        assert_eq!(text(&lines), want);
    }

    #[test]
    fn nothing_and_empty_lines_are_fine() {
        assert_eq!(text(&[]), "");
        let empty = ReadLine {
            text: String::new(),
            words: Vec::new(),
        };
        assert_eq!(text(&[empty, line(0.0, 0.0, "one")]), "\none");
    }
}
