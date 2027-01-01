use crate::*;

fn app(prefs: AppPrefs) -> Result<OcrCraftApp, ocrcraft_core::CoreError> {
    Ok(OcrCraftApp::with_state(
        OcrCraftEngine::new()?,
        AppPrefs {
            auto_ocr_after_scan: false,
            ..prefs
        },
    ))
}

/// Pretend the scanner delivered one double page for `desk`; returns the pages per desk.
fn scan_one_spread(app: &mut OcrCraftApp, desk: ScanDesk, name: &str) -> [usize; 3] {
    let dir = std::env::temp_dir().join(format!("ocrcraft_desk_{}_{name}", std::process::id()));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let file = dir.join("scan.png");
    let img = image::RgbImage::from_fn(400, 200, |x, _| {
        image::Rgb([if (195..205).contains(&x) { 40 } else { 240 }; 3])
    });
    assert!(img.save(&file).is_ok());
    let res = Ok(CommandResult::ScanCapture(
        ocrcraft_core::scanner::ScanCaptureReport {
            device_id: "test".to_string(),
            source: "flatbed".to_string(),
            mode: "document".to_string(),
            duplex: false,
            duplex_supported: None,
            requested_dpi: None,
            actual_dpi: None,
            output_dir: dir.to_string_lossy().into_owned(),
            files: vec![file.to_string_lossy().into_owned()],
            warnings: Vec::new(),
        },
    ));
    app.scanning = true;
    assert!(app.bg_tx.send(BgResult::ScanDone { desk, res }).is_ok());
    app.poll_background(&egui::Context::default());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!app.scanning);
    [0, 1, 2].map(|i| app.piles[i].pages.len())
}

#[test]
fn the_book_split_setting_leaves_documents_and_photos_whole() -> Result<(), ocrcraft_core::CoreError>
{
    let mut app = app(AppPrefs {
        auto_split_book_spread: true,
        ..AppPrefs::default()
    })?;
    assert_eq!(scan_one_spread(&mut app, ScanDesk::Doc, "doc"), [1, 0, 0]);
    assert_eq!(scan_one_spread(&mut app, ScanDesk::Photo, "pho"), [1, 0, 1]);
    assert_eq!(scan_one_spread(&mut app, ScanDesk::Book, "book"), [1, 2, 1]);
    assert_eq!(app.active_view, ActiveView::Scan(ScanDesk::Book));
    Ok(())
}

#[test]
fn the_icon_is_a_picture() {
    let icon = include_bytes!("../../../assets/icon.png");
    assert!(eframe::icon_data::from_png_bytes(icon).is_ok());
}

#[test]
fn every_page_of_a_tiff_becomes_a_page() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app(AppPrefs::default())?;
    let ctx = egui::Context::default();
    let dir = std::env::temp_dir().join(format!("ocrcraft_ui_tif_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("fax.tif");
    let mut out = tiff::encoder::TiffEncoder::new(std::fs::File::create(&file)?)?;
    for shade in [0_u8, 120, 255] {
        out.write_image::<tiff::encoder::colortype::Gray8>(30, 20, &[shade; 600])?;
    }
    drop(out);
    app.add_page_from_path(&ctx, ScanDesk::Doc, file);
    for _ in 0..400 {
        app.poll_background(&ctx);
        if !app.pile().pages.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let labels: Vec<&str> = app.pile().pages.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["fax.tif p.1", "fax.tif p.2", "fax.tif p.3"]);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_page_read_on_its_side_is_shown_upright() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app(AppPrefs::default())?;
    let ctx = egui::Context::default();
    let dir = std::env::temp_dir().join(format!("ocrcraft_ui_turn_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("side.png");
    image::RgbImage::new(100, 40).save(&file)?;
    app.add_page_from_path(&ctx, ScanDesk::Doc, file.clone());
    let mut done = CommandResult::Ocr {
        engine: "winrt".to_string(),
        source_path: file.to_string_lossy().into_owned(),
        text: "Dear".to_string(),
        words: vec![ocrcraft_core::ocr_winrt::OcrWordBox {
            text: "Dear".to_string(),
            bbox: [0.0, 0.0, 10.0, 20.0],
        }],
        language: "en".to_string(),
        confidence: None,
        deterministic_demo: false,
        page_count: 1,
        rotation: 90,
        readable: true,
        warnings: vec!["was turned".to_string()],
    };
    let page_id = app.pile().pages[0].id;
    let upright = upright_copy(&mut done, &dir.join("pages"), page_id)?;
    app.bg_tx.send(BgResult::OcrDone {
        page_id,
        upright,
        res: Ok(done),
    })?;
    app.poll_background(&ctx);
    let page = &app.pile().pages[0];
    let shown = page.file_path.clone().unwrap_or_default();
    assert_ne!(shown, file);
    assert_eq!(image::image_dimensions(&shown)?, (40, 100));
    // Turned clockwise, the left upper corner becomes the right upper one.
    assert_eq!(page.checked.words()[0].bbox, [20.0, 0.0, 40.0, 10.0]);
    assert_eq!(page.notes, ["was turned"]);
    assert_eq!(image::image_dimensions(&file)?, (100, 40));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_repaired_photo_is_compared_with_the_picture_as_opened() -> Result<(), ocrcraft_core::CoreError>
{
    let mut app = app(AppPrefs::default())?;
    let ctx = egui::Context::default();
    let dir = std::env::temp_dir().join(format!("ocrcraft_compare_{}", std::process::id()));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let file = dir.join("slide.png");
    let img = image::RgbImage::from_fn(40, 30, |x, _| image::Rgb([100 + x as u8; 3]));
    assert!(img.save(&file).is_ok());
    app.show_desk(ScanDesk::Photo);
    app.add_page_from_path(&ctx, ScanDesk::Photo, file);
    let opened = app.pile().active().and_then(|p| p.texture.clone());
    assert!(opened.is_some());

    // Two repairs in a row still compare with the first picture.
    for _ in 0..2 {
        let Some(page) = app.pile().active() else {
            break;
        };
        let page_id = page.id;
        let command = photo_repair::restore_fading(page.path_or_label());
        let res = app.engine.dispatch(command).map_err(|e| e.to_string());
        app.photo_done(&ctx, page_id, res);
    }
    assert_eq!(app.pile().pages.len(), 3);
    let before = app.pile().active().and_then(|p| p.before.clone());
    assert_eq!(before.map(|t| t.id()), opened.map(|t| t.id()));

    // Turned, the two pictures would no longer lie on top of each other.
    app.edit_active_image(&ctx, |path| Command::ImageRotate { path, degrees: 90 });
    assert!(app.pile().active().is_some_and(|p| p.before.is_none()));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn folder_repair_reports_back_to_the_page() -> Result<(), ocrcraft_core::CoreError> {
    let mut app = app(AppPrefs::default())?;
    let ctx = egui::Context::default();
    let dir = std::env::temp_dir().join(format!("ocrcraft_folder_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(&dir).is_ok());
    for name in ["a.png", "b.png"] {
        let img = image::RgbImage::from_fn(40, 30, |x, _| image::Rgb([100 + x as u8; 3]));
        assert!(img.save(dir.join(name)).is_ok());
    }
    app.show_desk(ScanDesk::Photo);
    // Chosen under Slides & Negatives, so it must not count under Prints.
    app.photo.steps.negative = Some(photo_repair::Negative::Colour);
    app.start_folder_repair(dir.clone());
    assert!(app.photo.folder_progress.is_some());
    // Up to a minute: a busy PC or a CI runner can be slow.
    for _ in 0..1200 {
        app.poll_background(&ctx);
        if app.photo.folder_progress.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(app.photo.last_output, Some(dir.join("repaired-fading")));
    assert!(
        app.last_status.contains("2 repaired"),
        "{}",
        app.last_status
    );
    assert!(dir.join("repaired-fading").join("b.png").is_file());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn right_to_left_books_get_the_right_half_first() -> Result<(), ocrcraft_core::CoreError> {
    let mut first_labels = Vec::new();
    for rtl in [false, true] {
        let mut app = app(AppPrefs {
            auto_split_book_spread: true,
            book_rtl_order: rtl,
            ..AppPrefs::default()
        })?;
        scan_one_spread(&mut app, ScanDesk::Book, if rtl { "rtl" } else { "ltr" });
        first_labels.push(app.piles[1].pages[0].label.clone());
    }
    assert!(first_labels[0].contains("left"), "{first_labels:?}");
    assert!(first_labels[1].contains("right"), "{first_labels:?}");
    Ok(())
}

#[test]
fn a_book_scan_ignores_what_was_scanned_before() -> Result<(), ocrcraft_core::CoreError> {
    let mut app = app(AppPrefs::default())?;
    app.show_desk(ScanDesk::Photo);
    app.photo_kind = PhotoKind::Film;
    // Film cannot be lit through Windows, so no scan may start.
    app.trigger_hardware_scan();
    assert!(!app.scanning);

    app.show_desk(ScanDesk::Book);
    let Command::ScanCapture { mode, dpi, .. } = app.scan_command() else {
        return Err(ocrcraft_core::CoreError::InvalidParameter(
            "not a scan command".to_string(),
        ));
    };
    assert_eq!((mode.as_str(), dpi), ("document", Some(300)));
    Ok(())
}

#[test]
fn glyph_allowlist_forbids_tofu_symbols() {
    let src = concat!(
        include_str!("check_ui.rs"),
        include_str!("main.rs"),
        include_str!("pdf_ui.rs"),
        include_str!("photo_repair.rs"),
        include_str!("photo_ui.rs"),
        include_str!("scan_desk.rs"),
        include_str!("scan_ui.rs"),
        include_str!("table_layout.rs"),
        include_str!("watch_ui.rs")
    );
    for ch in src.chars() {
        assert!(
            ch.is_ascii() || matches!(ch, '\u{00B0}' | '\u{00D7}' | '\u{00B7}' | '\u{2026}'),
            "disallowed non-ASCII glyph in egui source: U+{:04X}",
            ch as u32
        );
    }
}
