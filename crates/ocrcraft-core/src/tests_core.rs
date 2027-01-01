use crate::export::EpubChapter;
use crate::pdf::{PdfPageOp, PdfRedactionBox};
use crate::*;

#[test]
fn status_command_reports_version_and_engines() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::SystemStatus)?;
    if let CommandResult::Status {
        app,
        available_engines,
        total_engines,
        ..
    } = res
    {
        assert_eq!(app, "ocrcraft");
        assert!(available_engines >= 1);
        assert!(total_engines >= 4);
    }
    Ok(())
}

#[test]
fn ocr_process_rejects_traversal_and_unimplemented_engines() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    let bad = eng.dispatch(Command::OcrProcess {
        path: "../secret.png".to_string(),
        engine: "demo".to_string(),
        language: None,
    });
    assert!(matches!(bad, Err(CoreError::InvalidParameter(_))));

    let tmp = std::env::temp_dir().join(format!("ocrcraft_unimpl_{}.png", std::process::id()));
    let _ = std::fs::write(&tmp, b"stub");
    let unimpl = eng.dispatch(Command::OcrProcess {
        path: tmp.to_string_lossy().into_owned(),
        engine: "onnx-indra".to_string(),
        language: None,
    });
    let _ = std::fs::remove_file(&tmp);
    assert!(matches!(unimpl, Err(CoreError::NotImplemented(_))));
    Ok(())
}

#[test]
fn ocr_process_demo_oracle_is_deterministic() -> Result<(), CoreError> {
    let tmp = std::env::temp_dir().join(format!("ocrcraft_demo_{}.png", std::process::id()));
    let _ = std::fs::write(&tmp, b"stub");
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::OcrProcess {
        path: tmp.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
    })?;
    let _ = std::fs::remove_file(&tmp);
    if let CommandResult::Ocr {
        text,
        deterministic_demo,
        ..
    } = res
    {
        assert!(deterministic_demo);
        assert!(text.contains("ocrcraft_demo_"));
    }
    Ok(())
}

#[test]
fn corpus_register_and_fts5_search_roundtrip() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    eng.dispatch(Command::CorpusRegister {
        title: "Vienna Tax Receipt".to_string(),
        source_path: "receipt.png".to_string(),
        ocr_text: "Total EUR 42.00".to_string(),
        engine: "demo".to_string(),
        tags: vec!["tax".to_string()],
    })?;

    let found = eng.dispatch(Command::CorpusSearch {
        query: "vienna".to_string(),
    })?;
    if let CommandResult::CorpusItems { documents } = found {
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].title, "Vienna Tax Receipt");
    }
    Ok(())
}

#[test]
fn corpus_rejects_empty_title() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::CorpusRegister {
        title: "   ".to_string(),
        source_path: "a.png".to_string(),
        ocr_text: "hello".to_string(),
        engine: "demo".to_string(),
        tags: Vec::new(),
    });
    assert!(matches!(res, Err(CoreError::InvalidParameter(_))));
    Ok(())
}

#[test]
fn scan_list_returns_structured_inventory() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::ScanList)?;
    if let CommandResult::Scanners(inv) = res {
        assert!(!inv.supported_protocols.is_empty());
    }
    Ok(())
}

#[test]
fn persistent_sqlite_corpus_survives_reopen() -> Result<(), CoreError> {
    let db = std::env::temp_dir().join(format!("ocrcraft_persist_{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    {
        let mut eng = OcrCraftEngine::open_persistent(&db)?;
        eng.dispatch(Command::CorpusRegister {
            title: "Persistent Contract".to_string(),
            source_path: "contract.pdf".to_string(),
            ocr_text: "Signed in Vienna".to_string(),
            engine: "winrt".to_string(),
            tags: vec!["legal".to_string()],
        })?;
    }
    {
        let mut eng = OcrCraftEngine::open_persistent(&db)?;
        let res = eng.dispatch(Command::CorpusSearch {
            query: "contract".to_string(),
        })?;
        if let CommandResult::CorpusItems { documents } = res {
            assert_eq!(documents.len(), 1);
        }
    }
    let _ = std::fs::remove_file(&db);
    Ok(())
}

#[test]
fn image_commands_reject_missing_and_traversal_paths() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    assert!(matches!(
        eng.dispatch(Command::ImageRotate {
            path: "../evil.png".to_string(),
            degrees: 90,
        }),
        Err(CoreError::InvalidParameter(_))
    ));
    assert!(matches!(
        eng.dispatch(Command::ImageCheckBlank {
            path: "nonexistent_12345.png".to_string(),
            ink_threshold: 0.005,
        }),
        Err(CoreError::NotFound(_))
    ));
    Ok(())
}

#[test]
fn auto_engine_never_falls_back_to_demo() {
    let err = resolve_auto_engine(false, false, false);
    assert!(matches!(err, Err(CoreError::NotImplemented(_))));
    assert_eq!(resolve_auto_engine(true, false, false).ok(), Some("winrt"));
    // R1: cloud keys must NEVER cause `auto` to silently upload private documents.
    assert!(matches!(
        resolve_auto_engine(false, true, false),
        Err(CoreError::NotImplemented(_))
    ));
    assert!(matches!(
        resolve_auto_engine(false, false, true),
        Err(CoreError::NotImplemented(_))
    ));
}

#[test]
fn ocr_process_rejects_missing_file_even_for_demo() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::OcrProcess {
        path: "definitely_does_not_exist_99999.png".to_string(),
        engine: "demo".to_string(),
        language: None,
    });
    assert!(matches!(res, Err(CoreError::NotFound(_))));
    Ok(())
}

#[test]
fn ocr_confidence_is_none_when_engine_does_not_supply_it() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_conf_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let img_p = dir.join("c.png");
    assert!(
        image::RgbImage::from_pixel(32, 32, image::Rgb([255, 255, 255]))
            .save(&img_p)
            .is_ok()
    );
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::OcrProcess {
        path: img_p.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
    })?;
    let val =
        serde_json::to_value(&res).map_err(|e| CoreError::Processing(format!("json err: {e}")))?;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        val.get("confidence").is_none_or(serde_json::Value::is_null),
        "confidence must not be an invented constant, got: {:?}",
        val.get("confidence")
    );
    Ok(())
}

#[test]
fn ocr_process_rasterizes_real_pdf_via_hayro() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_pdf_hayro_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let img_p = dir.join("src.png");
    let pdf_p = dir.join("scan.pdf");
    assert!(
        image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]))
            .save(&img_p)
            .is_ok()
    );
    crate::pdf::create_searchable_pdf(
        &img_p.to_string_lossy(),
        &pdf_p.to_string_lossy(),
        &[],
        "Hayro test",
    )?;

    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::OcrProcess {
        path: pdf_p.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
    })?;
    let _ = std::fs::remove_dir_all(&dir);
    if let CommandResult::Ocr {
        engine,
        source_path,
        text,
        ..
    } = res
    {
        assert_eq!(engine, "demo");
        assert!(source_path.ends_with("scan.pdf"));
        assert!(text.contains("page_0001.png"));
    }
    Ok(())
}

#[test]
fn command_catalog_has_all_thirty_nine_commands() {
    let cat = command_catalog();
    assert_eq!(cat.len(), 40);
}

#[test]
fn dispatch_pdf_create_searchable_accepts_pdf_and_multipage_batch() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_p1p2_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let img1 = dir.join("p1.png");
    let img2 = dir.join("p2.png");
    assert!(
        image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]))
            .save(&img1)
            .is_ok()
    );
    assert!(
        image::RgbImage::from_pixel(120, 80, image::Rgb([240, 240, 240]))
            .save(&img2)
            .is_ok()
    );

    let mut eng = OcrCraftEngine::new()?;
    // P2: combine 2 images into 1 searchable PDF
    let multi_pdf = dir.join("multi.pdf");
    let r_multi = eng.dispatch(Command::PdfCreateSearchableBatch {
        image_paths: vec![
            img1.to_string_lossy().into_owned(),
            img2.to_string_lossy().into_owned(),
        ],
        output_path: multi_pdf.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
        overwrite: false,
    })?;
    if let CommandResult::SearchablePdf(rep) = r_multi {
        assert_eq!(rep.page_count, 2);
    }
    let insp = inspect_pdf(&multi_pdf.to_string_lossy())?;
    assert_eq!(insp.page_count, 2);

    // P1: pdf.create_searchable accepts a PDF input directly
    let re_ocr_pdf = dir.join("re_ocr.pdf");
    let r_p1 = eng.dispatch(Command::PdfCreateSearchable {
        image_path: multi_pdf.to_string_lossy().into_owned(),
        output_path: re_ocr_pdf.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
        overwrite: false,
    })?;
    if let CommandResult::SearchablePdf(rep) = r_p1 {
        assert_eq!(rep.page_count, 2);
    }

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn dispatch_export_rtf_roundtrip() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_disp_rtf_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let rtf_p = dir.join("doc.rtf");
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::ExportRtf {
        text: "# Heading\nBody line".to_string(),
        output_path: rtf_p.to_string_lossy().into_owned(),
        title: Some("Sample RTF".to_string()),
        overwrite: false,
    })?;
    assert!(matches!(res, CommandResult::Export(_)));
    assert!(rtf_p.is_file());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn dispatch_photo_pipeline_commands() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_disp_ph_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let img_p = dir.join("neg.png");
    assert!(
        image::RgbImage::from_pixel(32, 32, image::Rgb([200, 120, 80]))
            .save(&img_p)
            .is_ok()
    );
    let mut eng = OcrCraftEngine::new()?;
    let r1 = eng.dispatch(Command::PhotoInvertNegative {
        path: img_p.to_string_lossy().into_owned(),
        color_mode: "bw".to_string(),
        gamma: 1.0,
    })?;
    assert!(matches!(r1, CommandResult::PhotoProcess(_)));
    let r2 = eng.dispatch(Command::PhotoDespeckle {
        path: img_p.to_string_lossy().into_owned(),
        radius: 1,
    })?;
    assert!(matches!(r2, CommandResult::PhotoProcess(_)));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn dispatch_batch_process_folder_empty_dir_returns_zero() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_disp_bat_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::BatchProcessFolder {
        inbox_dir: dir.to_string_lossy().into_owned(),
        output_dir: None,
        engine: "demo".to_string(),
        language: None,
        create_searchable_pdf: false,
        organize: false,
        move_processed: false,
    })?;
    if let CommandResult::Batch(rep) = res {
        assert_eq!(rep.processed_count, 0);
        assert_eq!(rep.failed_count, 0);
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn dispatch_organize_classify_returns_category() -> Result<(), CoreError> {
    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::OrganizeClassify {
        title: "March Receipt".to_string(),
        text: "Kassenbon 2026-03-10 Subtotal EUR 19.99".to_string(),
    })?;
    if let CommandResult::Classification(cls) = res {
        assert_eq!(cls.category, "receipt");
        assert_eq!(cls.detected_amount.as_deref(), Some("EUR 19.99"));
    }
    Ok(())
}

#[test]
fn dispatch_export_docx_and_xlsx_roundtrip() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_disp_exp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut eng = OcrCraftEngine::new()?;
    let r1 = eng.dispatch(Command::ExportDocx {
        text: "# Test\nHello world".to_string(),
        output_path: dir.join("a.docx").to_string_lossy().into_owned(),
        title: Some("Test".to_string()),
        overwrite: false,
    })?;
    assert!(matches!(r1, CommandResult::Export(_)));
    let r2 = eng.dispatch(Command::ExportXlsx {
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_string(),
        output_path: dir.join("a.xlsx").to_string_lossy().into_owned(),
        overwrite: false,
    })?;
    assert!(matches!(r2, CommandResult::Export(_)));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn dispatch_pdf_create_searchable_uses_demo_engine() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_disp_pdf_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let img_p = dir.join("p.png");
    let pdf_p = dir.join("p.pdf");
    assert!(
        image::RgbImage::from_pixel(120, 80, image::Rgb([255, 255, 255]))
            .save(&img_p)
            .is_ok()
    );

    let mut eng = OcrCraftEngine::new()?;
    let res = eng.dispatch(Command::PdfCreateSearchable {
        image_path: img_p.to_string_lossy().into_owned(),
        output_path: pdf_p.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
        overwrite: false,
    })?;
    assert!(matches!(res, CommandResult::SearchablePdf(_)));
    assert!(pdf_p.exists());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn all_output_path_commands_refuse_overwrite_by_default_and_redact_never_overwrites_source(
) -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_t2_ow_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;

    let img_p = dir.join("src.png");
    assert!(
        image::RgbImage::from_pixel(80, 60, image::Rgb([255, 255, 255]))
            .save(&img_p)
            .is_ok()
    );
    let mut eng = OcrCraftEngine::new()?;
    let src_pdf = dir.join("src.pdf");
    eng.dispatch(Command::PdfCreateSearchable {
        image_path: img_p.to_string_lossy().into_owned(),
        output_path: src_pdf.to_string_lossy().into_owned(),
        engine: "demo".to_string(),
        language: None,
        overwrite: false,
    })?;

    let sentinel = b"DO_NOT_OVERWRITE_SENTINEL";
    let targets: Vec<std::path::PathBuf> = [
        "keep_spdf.pdf",
        "keep_batch.pdf",
        "keep_xfm.pdf",
        "keep_red.pdf",
        "keep.docx",
        "keep.rtf",
        "keep.xlsx",
        "keep.epub",
    ]
    .iter()
    .map(|name| {
        let p = dir.join(name);
        let _ = std::fs::write(&p, sentinel);
        p
    })
    .collect();

    let img_s = img_p.to_string_lossy().into_owned();
    let src_pdf_s = src_pdf.to_string_lossy().into_owned();
    let t_str = |i: usize| targets[i].to_string_lossy().into_owned();

    // 1-8: All 8 output_path commands refuse existing file when overwrite = false
    assert!(eng
        .dispatch(Command::PdfCreateSearchable {
            image_path: img_s.clone(),
            output_path: t_str(0),
            engine: "demo".to_string(),
            language: None,
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::PdfCreateSearchableBatch {
            image_paths: vec![img_s.clone()],
            output_path: t_str(1),
            engine: "demo".to_string(),
            language: None,
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::PdfTransform {
            path: src_pdf_s.clone(),
            output_path: t_str(2),
            plan: vec![PdfPageOp {
                index: 0,
                rotation: 0
            }],
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::PdfRedact {
            path: src_pdf_s.clone(),
            output_path: t_str(3),
            redactions: vec![PdfRedactionBox {
                page_index: 0,
                rect: [0.1, 0.1, 0.5, 0.5],
            }],
            dpi: 150,
            keep_unredacted_searchable: true,
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::ExportDocx {
            text: "Hello".to_string(),
            output_path: t_str(4),
            title: None,
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::ExportRtf {
            text: "Hello".to_string(),
            output_path: t_str(5),
            title: None,
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::ExportXlsx {
            text: "A\tB".to_string(),
            output_path: t_str(6),
            overwrite: false,
        })
        .is_err());
    assert!(eng
        .dispatch(Command::ExportEpub {
            title: "T".to_string(),
            author: "A".to_string(),
            chapters: vec![EpubChapter {
                title: "C1".to_string(),
                text: "Body".to_string()
            }],
            output_path: t_str(7),
            overwrite: false,
        })
        .is_err());

    for p in &targets {
        let bytes =
            std::fs::read(p).map_err(|e| CoreError::Processing(format!("read sentinel: {e}")))?;
        assert_eq!(bytes, sentinel, "sentinel file must remain untouched");
    }

    // pdf.redact must ALWAYS refuse overwriting its own source even with overwrite = true
    assert!(eng
        .dispatch(Command::PdfRedact {
            path: src_pdf_s.clone(),
            output_path: src_pdf_s.clone(),
            redactions: vec![PdfRedactionBox {
                page_index: 0,
                rect: [0.1, 0.1, 0.5, 0.5],
            }],
            dpi: 150,
            keep_unredacted_searchable: true,
            overwrite: true,
        })
        .is_err());

    // Passing overwrite = true succeeds on a distinct target
    eng.dispatch(Command::ExportDocx {
        text: "Replaced".to_string(),
        output_path: t_str(4),
        title: None,
        overwrite: true,
    })?;
    let new_bytes = std::fs::read(&targets[4])
        .map_err(|e| CoreError::Processing(format!("read replaced: {e}")))?;
    assert_ne!(new_bytes, sentinel);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn redact_pdf_300dpi_keeps_unredacted_page_searchable() -> Result<(), CoreError> {
    let dir = std::env::temp_dir().join(format!("ocrcraft_redact300_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(e.to_string()))?;
    let p1 = dir.join("p1.png");
    let p2 = dir.join("p2.png");
    let src_pdf = dir.join("src.pdf");
    let out_pdf = dir.join("redacted.pdf");

    for p in [&p1, &p2] {
        image::RgbImage::from_pixel(200, 200, image::Rgb([255, 255, 255]))
            .save(p)
            .map_err(|e| CoreError::Processing(e.to_string()))?;
    }
    crate::pdf::create_multipage_searchable_pdf(
        &[
            crate::pdf::SearchablePageInput {
                image_path: p1,
                words: Vec::new(),
                fallback_text: "PUBLIC_PAGE_ONE_TEXT".to_string(),
                rotation: 0,
            },
            crate::pdf::SearchablePageInput {
                image_path: p2,
                words: Vec::new(),
                fallback_text: "TOP_SECRET_PAGE_TWO".to_string(),
                rotation: 0,
            },
        ],
        &src_pdf.to_string_lossy(),
    )?;

    let rep = crate::pdf::redact_pdf_with_options(
        &src_pdf.to_string_lossy(),
        &out_pdf.to_string_lossy(),
        &[PdfRedactionBox {
            page_index: 1,
            rect: [0.2, 0.2, 0.8, 0.8],
        }],
        300,
        true,
    )?;
    assert_eq!(rep.page_count, 2);
    assert_eq!(rep.raster_dpi, 300);
    assert_eq!(rep.redactions_applied, 1);

    let insp = crate::pdf::inspect_pdf(&out_pdf.to_string_lossy())?;
    assert!(
        insp.pages[0].text_preview.contains("PUBLIC_PAGE_ONE_TEXT"),
        "unredacted page must stay searchable: {:?}",
        insp.pages[0]
    );
    assert!(
        !insp.pages[1].text_preview.contains("TOP_SECRET"),
        "redacted page must strip hidden text: {:?}",
        insp.pages[1]
    );
    assert_eq!(insp.pages[1].char_count, 0);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
