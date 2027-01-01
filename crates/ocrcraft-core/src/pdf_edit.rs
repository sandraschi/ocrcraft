//! PDF Studio saving: page order, turning, dropping and blacking out in one step.

use std::path::Path;

use crate::pdf::{redact_pdf, transform_pdf, PdfPageOp, PdfRedactionBox, TempFolder};
use crate::{is_same_file_target, CoreError};

/// A rectangle `[x0, y0, x1, y1]` with values from 0 to 1, measured from the top left.
pub type PageRect = [f32; 4];

/// One page of the new file.
#[derive(Debug, Clone, PartialEq)]
pub struct PageEdit {
    /// Index of the page in the opened file.
    pub index: usize,
    /// Clockwise turn in degrees, on top of how the page is shown in the opened file.
    pub rotation: i64,
    /// Areas to black out, placed on the page as the opened file shows it.
    pub redactions: Vec<PageRect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfEditReport {
    pub output_path: String,
    pub pages: usize,
    pub redactions: usize,
}

/// Where a rectangle lies after the page was turned clockwise by `degrees`.
pub fn turn_rect(rect: PageRect, degrees: i64) -> PageRect {
    let [x0, y0, x1, y1] = rect;
    match degrees.rem_euclid(360) {
        90 => [1.0 - y1, x0, 1.0 - y0, x1],
        180 => [1.0 - x1, 1.0 - y1, 1.0 - x0, 1.0 - y0],
        270 => [y0, 1.0 - x1, y1, 1.0 - x0],
        _ => rect,
    }
}

/// Save the chosen pages of `source` as a new PDF. The opened file is never overwritten.
/// `source_pages` is the page count the edits were made for.
pub fn save_edited_pdf(
    source: &str,
    output: &str,
    source_pages: usize,
    edits: &[PageEdit],
) -> Result<PdfEditReport, CoreError> {
    if is_same_file_target(source, output) {
        return Err(CoreError::InvalidParameter(
            "choose another file name; the opened pdf is never overwritten".to_string(),
        ));
    }
    let plan: Vec<PdfPageOp> = edits
        .iter()
        .map(|e| PdfPageOp {
            index: e.index,
            rotation: e.rotation,
        })
        .collect();
    let redactions: Vec<PdfRedactionBox> = edits
        .iter()
        .enumerate()
        .flat_map(|(page_index, e)| {
            e.redactions.iter().map(move |rect| PdfRedactionBox {
                page_index,
                rect: turn_rect(*rect, e.rotation),
            })
        })
        .collect();

    let temp = TempFolder(std::env::temp_dir().join(format!(
        "ocrcraft_edit_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    )));
    let arranged = temp.0.join("arranged.pdf").to_string_lossy().into_owned();
    let report = transform_pdf(source, &arranged, &plan)?;
    if report.input_pages != source_pages {
        return Err(CoreError::Processing(
            "the pdf was changed after it was opened; open it again".to_string(),
        ));
    }
    if redactions.is_empty() {
        if let Some(parent) = Path::new(output).parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::Processing(format!("failed creating output dir: {e}")))?;
        }
        std::fs::copy(&arranged, output)
            .map_err(|e| CoreError::Processing(format!("failed saving pdf: {e}")))?;
    } else {
        redact_pdf(&arranged, output, &redactions)?;
    }
    Ok(PdfEditReport {
        output_path: output.to_string(),
        pages: report.output_pages,
        redactions: redactions.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{inspect_pdf, render_pdf_pages};
    use image::{Rgb, RgbaImage};
    use lopdf::content::{Content, Operation};
    use lopdf::{dictionary, Document, Object, Stream};
    use std::path::PathBuf;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ocrcraft_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert!(std::fs::create_dir_all(&dir).is_ok());
            Self(dir)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Three pages (red, green, blue in the top left quarter) in two branches. Size, fonts and
    /// a quarter turn of the last page are only given on the branches. A bookmark points at page 2.
    fn nested_pdf(path: &str) -> Result<(), CoreError> {
        let err = |e: lopdf::Error| CoreError::Processing(e.to_string());
        let mut doc = Document::with_version("1.5");
        let root_id = doc.new_object_id();
        let branches = [doc.new_object_id(), doc.new_object_id()];
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let mut pages = Vec::new();
        for (i, (word, branch)) in [("ALPHA", 0), ("BRAVO", 0), ("CHARLIE", 1)]
            .into_iter()
            .enumerate()
        {
            let colour: Vec<Object> = (0..3).map(|c| i64::from(c == i).into()).collect();
            let content = Content {
                operations: vec![
                    Operation::new("rg", colour),
                    Operation::new("re", vec![0.into(), 200.into(), 100.into(), 200.into()]),
                    Operation::new("f", vec![]),
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 12.into()]),
                    Operation::new("Td", vec![10.into(), 50.into()]),
                    Operation::new("Tj", vec![Object::string_literal(word)]),
                    Operation::new("ET", vec![]),
                ],
            };
            let stream =
                doc.add_object(Stream::new(dictionary! {}, content.encode().map_err(err)?));
            pages.push(doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => branches[branch], "Contents" => stream,
            }));
        }
        let shared = dictionary! {
            "Type" => "Pages", "Parent" => root_id,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 400.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        };
        let mut first = shared.clone();
        first.set("Kids", vec![pages[0].into(), pages[1].into()]);
        first.set("Count", 2);
        let mut second = shared;
        second.set("Kids", vec![pages[2].into()]);
        second.set("Count", 1);
        second.set("Rotate", 90);
        doc.objects.insert(branches[0], first.into());
        doc.objects.insert(branches[1], second.into());
        doc.objects.insert(
            root_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Count" => 3,
                "Kids" => vec![branches[0].into(), branches[1].into()],
            }),
        );
        let bookmark = doc.add_object(dictionary! {
            "Title" => Object::string_literal("Second"),
            "Dest" => vec![pages[1].into(), "Fit".into()],
        });
        let outlines = doc.add_object(dictionary! {
            "Type" => "Outlines", "First" => bookmark, "Last" => bookmark, "Count" => 1,
        });
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => root_id, "Outlines" => outlines,
        });
        doc.trailer.set("Root", catalog);
        doc.save(path)
            .map(|_| ())
            .map_err(|e| CoreError::Processing(e.to_string()))
    }

    fn render(path: &str) -> Result<Vec<RgbaImage>, CoreError> {
        let mut out = Vec::new();
        render_pdf_pages(path, 72.0, None, |_, _, img| {
            out.push(img);
            Ok(true)
        })?;
        Ok(out)
    }

    /// Colour at a position given in parts of the page size.
    fn colour(img: &RgbaImage, x: f32, y: f32) -> Rgb<u8> {
        let p = img.get_pixel(
            (x * img.width() as f32) as u32,
            (y * img.height() as f32) as u32,
        );
        Rgb([p[0], p[1], p[2]])
    }

    fn edit(index: usize, rotation: i64, redactions: Vec<PageRect>) -> PageEdit {
        PageEdit {
            index,
            rotation,
            redactions,
        }
    }

    #[test]
    fn turning_a_rect_four_times_brings_it_back() {
        let rect = [0.0, 0.0, 0.5, 0.25];
        assert_eq!(turn_rect(rect, 90), [0.75, 0.0, 1.0, 0.5]);
        assert_eq!(turn_rect(rect, 180), [0.5, 0.75, 1.0, 1.0]);
        assert_eq!(turn_rect(turn_rect(rect, 90), 270), rect);
        assert_eq!(turn_rect(turn_rect(rect, -90), 90), rect);
    }

    #[test]
    fn pages_keep_size_font_and_turn_when_rearranged() -> Result<(), CoreError> {
        let dir = Folder::new("edit_order");
        let (src, out) = (dir.path("in.pdf"), dir.path("out.pdf"));
        nested_pdf(&src)?;
        let before = render(&src)?;
        assert_eq!(before[2].dimensions(), (400, 200));

        let rep = save_edited_pdf(&src, &out, 3, &[edit(2, 0, vec![]), edit(0, 90, vec![])])?;
        assert_eq!((rep.pages, rep.redactions), (2, 0));
        let after = render(&out)?;
        assert_eq!(after.len(), 2);
        assert_eq!(after[0], before[2]);
        // Red was top left; turned clockwise it is top right.
        assert_eq!(after[1].dimensions(), (400, 200));
        assert_eq!(colour(&after[1], 0.75, 0.25), Rgb([255, 0, 0]));
        assert_eq!(colour(&after[1], 0.25, 0.25), Rgb([255, 255, 255]));
        assert!(inspect_pdf(&out)?.pages[0].text_preview.contains("CHARLIE"));
        Ok(())
    }

    #[test]
    fn a_dropped_page_is_gone_even_with_a_bookmark_on_it() -> Result<(), CoreError> {
        let dir = Folder::new("edit_drop");
        let (src, out) = (dir.path("in.pdf"), dir.path("out.pdf"));
        nested_pdf(&src)?;
        let holds = |path: &str, word: &str| -> Result<bool, CoreError> {
            let doc = Document::load(path).map_err(|e| CoreError::Processing(e.to_string()))?;
            Ok(doc.objects.values().any(|o| {
                o.as_stream().is_ok_and(|s| {
                    let data = s.decompressed_content().unwrap_or(s.content.clone());
                    String::from_utf8_lossy(&data).contains(word)
                })
            }))
        };
        assert!(holds(&src, "BRAVO")?);
        save_edited_pdf(&src, &out, 3, &[edit(0, 0, vec![]), edit(2, 0, vec![])])?;
        assert!(holds(&out, "ALPHA")?);
        assert!(!holds(&out, "BRAVO")?);
        Ok(())
    }

    #[test]
    fn a_box_blacks_out_the_same_spot_on_a_moved_and_turned_page() -> Result<(), CoreError> {
        let dir = Folder::new("edit_box");
        let (src, out) = (dir.path("in.pdf"), dir.path("out.pdf"));
        nested_pdf(&src)?;
        for turn in [0, 90, 180, 270] {
            // The coloured quarter of page 1, which becomes the second page.
            let rect = [0.0, 0.0, 0.5, 0.5];
            let edits = [edit(1, 0, vec![]), edit(0, turn, vec![rect])];
            let rep = save_edited_pdf(&src, &out, 3, &edits)?;
            assert_eq!((rep.pages, rep.redactions), (2, 1));
            let pages = render(&out)?;
            let green = colour(&pages[0], 0.25, 0.25);
            assert!(green[0] < 5 && green[1] > 250 && green[2] < 5, "{green:?}");
            // The word further down is red as well, so look only at the box and just around it.
            let [x0, y0, x1, y1] = turn_rect(rect, turn);
            let (w, h) = (pages[1].width() as f32, pages[1].height() as f32);
            let red = pages[1].enumerate_pixels().any(|(x, y, p)| {
                let (x, y) = (x as f32 / w, y as f32 / h);
                let near = x > x0 - 0.05 && x < x1 + 0.05 && y > y0 - 0.05 && y < y1 + 0.05;
                near && p[0] > 100 && p[1] < 100
            });
            assert!(!red, "red still visible after turning by {turn}");
            let middle = colour(&pages[1], (x0 + x1) / 2.0, (y0 + y1) / 2.0);
            assert_eq!(middle, Rgb([0, 0, 0]), "turn {turn}");
            let insp = inspect_pdf(&out)?;
            assert_eq!(insp.pages[1].char_count, 0);
        }
        Ok(())
    }

    #[test]
    fn the_opened_file_is_never_overwritten() -> Result<(), CoreError> {
        let dir = Folder::new("edit_same");
        let src = dir.path("in.pdf");
        nested_pdf(&src)?;
        let bytes = std::fs::read(&src).unwrap_or_default();
        assert!(save_edited_pdf(&src, &src, 3, &[edit(0, 0, vec![])]).is_err());
        // A page count that no longer fits means the file changed after opening.
        let out = dir.path("out.pdf");
        assert!(save_edited_pdf(&src, &out, 2, &[edit(0, 0, vec![])]).is_err());
        assert!(!Path::new(&out).exists());
        assert_eq!(std::fs::read(&src).unwrap_or_default(), bytes);
        Ok(())
    }
}
