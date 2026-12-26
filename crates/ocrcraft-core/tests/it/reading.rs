use image::GrayImage;
use serde_json::json;

use crate::{letter, reader_is_missing, run, save_tiff, words_found, Folder, LETTER};

fn blank(shade: u8) -> GrayImage {
    GrayImage::from_pixel(300, 200, image::Luma([shade]))
}

#[test]
fn every_page_of_a_tiff_is_read() {
    let dir = Folder::new("tiff_text");
    let scan = dir.file("scan.tif");
    save_tiff(&scan, &[blank(255), blank(250), blank(245)]);
    let read = run("ocr.process", json!({ "path": scan, "engine": "demo" })).unwrap();
    let text = read["text"].as_str().unwrap();
    for page in 1..=3 {
        assert!(text.contains(&format!("--- Page {page} ---")), "{text}");
    }
    assert_eq!(read["page_count"], 3);
}

#[test]
fn a_searchable_pdf_has_every_page_of_a_tiff() {
    let dir = Folder::new("tiff_pdf");
    let (scan, pdf) = (dir.file("scan.tif"), dir.file("scan.pdf"));
    // Pages of different shape, so that three copies of the first would be noticed.
    let wide = GrayImage::from_pixel(600, 200, image::Luma([255]));
    save_tiff(&scan, &[blank(255), wide, blank(245)]);
    let made = run(
        "pdf.create_searchable",
        json!({ "image_path": scan, "output_path": pdf, "engine": "demo" }),
    )
    .unwrap();
    assert_eq!(made["page_count"], 3);
    let pages = lopdf::Document::load(&pdf).unwrap();
    let widths: Vec<f32> = pages
        .get_pages()
        .values()
        .map(|id| {
            let page = pages.get_dictionary(*id).unwrap();
            let area = page.get(b"MediaBox").unwrap().as_array().unwrap();
            area[2].as_float().unwrap()
        })
        .collect();
    assert!(
        widths[1] > widths[0] && widths[0] == widths[2],
        "{widths:?}"
    );
}

#[test]
fn a_hot_folder_keeps_every_page_of_a_tiff() {
    let dir = Folder::new("tiff_batch");
    save_tiff(&dir.file("fax.tif"), &[blank(255), blank(250)]);
    let report = run(
        "batch.process_folder",
        json!({ "inbox_dir": dir.0, "engine": "demo" }),
    )
    .unwrap();
    let item = &report["items"][0];
    assert_eq!(item["status"], "ok");
    let pdf = lopdf::Document::load(item["searchable_pdf"].as_str().unwrap()).unwrap();
    assert_eq!(pdf.get_pages().len(), 2);
    let text = std::fs::read_to_string(item["organized_markdown"].as_str().unwrap()).unwrap();
    assert!(text.contains("--- Page 2 ---"), "{text}");
}

#[test]
fn picture_commands_say_so_instead_of_dropping_pages() {
    let dir = Folder::new("tiff_image");
    let scan = dir.file("scan.tif");
    save_tiff(&scan, &[blank(255), blank(250)]);
    for (id, params) in [
        ("image.rotate", json!({ "path": scan, "degrees": 90 })),
        ("photo.despeckle", json!({ "path": scan })),
    ] {
        let err = run(id, params).unwrap_err();
        assert!(err.contains("2 pages"), "{id}: {err}");
    }
}

#[test]
fn a_damaged_tiff_is_an_error_and_not_a_shorter_document() {
    let dir = Folder::new("tiff_broken");
    let scan = dir.file("scan.tif");
    save_tiff(&scan, &[blank(255), blank(250)]);
    let mut raw = std::fs::read(&scan).unwrap();
    // The place of the second page's directory now lies behind the end of the file.
    let first = u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
    let entries = usize::from(u16::from_le_bytes([raw[first], raw[first + 1]]));
    let next = first + 2 + entries * 12;
    raw[next..next + 4].copy_from_slice(&0x7fff_ffff_u32.to_le_bytes());
    std::fs::write(&scan, &raw).unwrap();
    assert!(run("ocr.process", json!({ "path": scan, "engine": "demo" })).is_err());

    // A directory that names itself as the next one must not be followed for ever.
    raw[next..next + 4].copy_from_slice(&(first as u32).to_le_bytes());
    std::fs::write(&scan, &raw).unwrap();
    assert!(run("ocr.process", json!({ "path": scan, "engine": "demo" })).is_err());
}

#[test]
fn turned_pages_are_read_and_the_words_lie_on_the_given_picture() {
    if reader_is_missing() {
        return;
    }
    let dir = Folder::new("turned");
    let upright = letter();
    let all = LETTER.split_whitespace().count();
    let turned = [
        (0, upright.clone()),
        // To be turned by so many degrees to stand upright again.
        (270, image::imageops::rotate90(&upright)),
        (180, image::imageops::rotate180(&upright)),
        (90, image::imageops::rotate270(&upright)),
    ];
    for (degrees, page) in turned {
        let scan = dir.file(&format!("scan{degrees}.png"));
        page.save(&scan).unwrap();
        let read = run("ocr.process", json!({ "path": scan, "language": "en" }))
            .or_else(|_| run("ocr.process", json!({ "path": scan })))
            .unwrap();
        let text = read["text"].as_str().unwrap();
        assert!(words_found(text) * 10 >= all * 9, "{degrees}: {text}");
        assert_eq!(read["rotation"], degrees);
        assert_eq!(read["readable"], true);

        // "Dear" stands at the top left of the letter, wherever that is on the scan.
        let words = read["words"].as_array().unwrap();
        let dear = words.iter().find(|w| w["text"] == "Dear").unwrap();
        let at = |i: usize| dear["bbox"][i].as_f64().unwrap() as f32;
        let (x, y) = ((at(0) + at(2)) / 2.0, (at(1) + at(3)) / 2.0);
        let (w, h) = (page.width() as f32, page.height() as f32);
        let (left, top) = match degrees {
            270 => (y / h, 1.0 - x / w),
            180 => (1.0 - x / w, 1.0 - y / h),
            90 => (1.0 - y / h, x / w),
            _ => (x / w, y / h),
        };
        assert!(left < 0.3 && top < 0.3, "{degrees}: {left} {top}");
    }
}

#[test]
fn a_searchable_pdf_of_a_turned_page_stands_upright() {
    if reader_is_missing() {
        return;
    }
    let dir = Folder::new("turned_pdf");
    let (scan, pdf) = (dir.file("scan.png"), dir.file("scan.pdf"));
    image::imageops::rotate90(&letter()).save(&scan).unwrap();
    let made = run(
        "pdf.create_searchable",
        json!({ "image_path": scan, "output_path": pdf }),
    )
    .unwrap();
    let side = |key: &str| made[key].as_f64().unwrap();
    assert!(side("height_pt") > side("width_pt"));
    let pages = run("pdf.inspect", json!({ "path": pdf })).unwrap();
    let text = pages["pages"][0]["text_preview"].as_str().unwrap();
    assert!(text.contains("evening"), "{text}");
}

#[test]
fn a_page_that_cannot_be_read_stays_in_the_inbox() {
    if reader_is_missing() {
        return;
    }
    let dir = Folder::new("noise");
    // Black marks that are no letters, and a page with nothing on it.
    let mut marks = GrayImage::from_pixel(900, 900, image::Luma([255]));
    let mut seed = 7u32;
    for _ in 0..160 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let (x, y) = ((seed >> 8) % 860, (seed >> 18) % 860);
        for i in 0..(seed >> 5) % 30 + 4 {
            for t in 0..5 {
                marks.put_pixel(
                    (x + i).min(899),
                    (y + t + i * (seed % 3)).min(899),
                    image::Luma([0]),
                );
            }
        }
    }
    marks.save(dir.file("marks.png")).unwrap();
    blank(255).save(dir.file("empty.png")).unwrap();
    letter().save(dir.file("letter.png")).unwrap();

    let report = run("batch.process_folder", json!({ "inbox_dir": dir.0 })).unwrap();
    assert_eq!(report["processed_count"], 1, "{report:#}");
    assert_eq!(report["review_count"], 2, "{report:#}");
    for item in report["items"].as_array().unwrap() {
        let name = item["source_file"].as_str().unwrap();
        if name.ends_with("letter.png") {
            assert_eq!(item["status"], "ok");
            assert!(!dir.file("letter.png").exists());
        } else {
            assert_eq!(item["status"], "needs_review", "{item:#}");
            assert!(!item["warnings"].as_array().unwrap().is_empty());
            assert!(item["organized_markdown"].is_null() && item["moved_to"].is_null());
            assert!(std::path::Path::new(name).is_file());
        }
    }
}

#[test]
fn an_empty_result_comes_with_a_warning() {
    if reader_is_missing() {
        return;
    }
    let dir = Folder::new("empty");
    let scan = dir.file("empty.png");
    blank(255).save(&scan).unwrap();
    let read = run("ocr.process", json!({ "path": scan })).unwrap();
    assert_eq!(read["readable"], false);
    let warning = read["warnings"][0].as_str().unwrap();
    assert!(warning.contains("no text"), "{warning}");
}

#[test]
fn a_language_windows_cannot_read_names_the_missing_pack() {
    if reader_is_missing() {
        return;
    }
    let dir = Folder::new("language");
    let scan = dir.file("letter.png");
    letter().save(&scan).unwrap();
    let listed = run("ocr.languages", json!(null)).unwrap();
    let tags: Vec<&str> = listed["languages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["tag"].as_str().unwrap())
        .collect();
    // Icelandic is not offered by any Windows reader.
    let err = run("ocr.process", json!({ "path": scan, "language": "is" })).unwrap_err();
    assert!(err.contains("(is)") && err.contains(tags[0]), "{err}");
    let err = run("ocr.process", json!({ "path": scan, "language": "??" })).unwrap_err();
    assert!(err.contains("invalid_parameter"), "{err}");

    let read = run("ocr.process", json!({ "path": scan, "language": tags[0] })).unwrap();
    assert_eq!(read["language"], tags[0]);
}

#[test]
fn very_large_scans_are_read_with_places_on_the_original() {
    if reader_is_missing() {
        return;
    }
    let dir = Folder::new("large");
    // The letter near the end of a page that is longer than Windows accepts.
    let page = letter();
    let page = image::imageops::resize(&page, 2200, 3000, image::imageops::FilterType::Triangle);
    let mut large = GrayImage::from_pixel(2200, 10_500, image::Luma([255]));
    image::imageops::replace(&mut large, &page, 0, 7000);
    let scan = dir.file("large.png");
    large.save(&scan).unwrap();
    let read = run("ocr.process", json!({ "path": scan })).unwrap();
    assert!(words_found(read["text"].as_str().unwrap()) > 30);
    let words = read["words"].as_array().unwrap();
    let edge = |word: &str, i: usize| {
        let found = words.iter().find(|w| w["text"] == word).unwrap();
        found["bbox"][i].as_f64().unwrap()
    };
    // On the letter "Dear" starts at 90, 90 and "Holm" ends at 388, 752.
    let near = |value: f64, wanted: f64| (value - wanted).abs() < 30.0;
    assert!(near(edge("Dear", 0), 180.0) && near(edge("Dear", 1), 7180.0));
    assert!(near(edge("Holm", 2), 776.0) && near(edge("Holm", 3), 8504.0));
}

#[test]
fn names_with_two_dots_are_fine_and_parent_folders_are_not() {
    let dir = Folder::new("dots");
    let scan = dir.file("report..final.png");
    blank(255).save(&scan).unwrap();
    let pdf = dir.file("report..final.pdf");
    run("ocr.process", json!({ "path": scan, "engine": "demo" })).unwrap();
    run("image.rotate", json!({ "path": scan, "degrees": 90 })).unwrap();
    run(
        "pdf.create_searchable",
        json!({ "image_path": scan, "output_path": pdf, "engine": "demo" }),
    )
    .unwrap();
    run("pdf.inspect", json!({ "path": pdf })).unwrap();
    run(
        "export.docx",
        json!({ "text": "a", "output_path": dir.file("a..b.docx") }),
    )
    .unwrap();
    let out = dir.file("x/../y.docx");
    for (id, params) in [
        (
            "ocr.process",
            json!({ "path": dir.file("x/../report..final.png") }),
        ),
        ("export.docx", json!({ "text": "a", "output_path": out })),
    ] {
        let err = run(id, params).unwrap_err();
        assert!(err.contains("'..'"), "{id}: {err}");
    }
}
