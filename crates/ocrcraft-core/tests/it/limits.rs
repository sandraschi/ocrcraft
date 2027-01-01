//! An agent stays inside the folders it was given.

use std::path::Path;

use ocrcraft_core::roots::Roots;
use ocrcraft_core::OcrCraftEngine;
use serde_json::json;

use crate::{run_in, Folder};

fn page(path: &Path) {
    let white = image::GrayImage::from_pixel(60, 40, image::Luma([255]));
    white.save(path).unwrap();
}

/// Folders `read`, `write` and `outside` with a page in each, and an engine for the first two.
fn agent(dir: &Folder) -> OcrCraftEngine {
    for name in ["read", "write", "outside"] {
        std::fs::create_dir_all(dir.file(name)).unwrap();
        page(&dir.file(name).join("page.png"));
    }
    let roots = Roots::new(&[dir.file("read")], &[dir.file("write")]).unwrap();
    let mut engine = OcrCraftEngine::new().unwrap();
    engine.limit_to(roots);
    engine
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        // mklink takes a forward slash for a switch.
        .args([link, target].map(|p| p.to_string_lossy().replace('/', "\\")))
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[test]
fn both_folders_are_needed() {
    let dir = Folder::new("roots_needed");
    let here = [dir.0.clone()];
    assert!(Roots::new(&here, &here).is_ok());
    assert!(Roots::new(&[], &here).is_err() && Roots::new(&here, &[]).is_err());
    assert!(Roots::new(&here, &[dir.file("gone")]).is_err());
    page(&dir.file("file.png"));
    assert!(Roots::new(&here, &[dir.file("file.png")]).is_err());
}

#[test]
fn reading_and_writing_stay_inside() {
    let dir = Folder::new("roots_plain");
    let mut agent = agent(&dir);
    let mut read = |path: &str| {
        let params = json!({ "path": path, "engine": "demo" });
        run_in(&mut agent, "ocr.process", params)
    };
    let at = |name: &str| dir.file(name).to_string_lossy().into_owned();
    for fine in ["read/page.png", "write/page.png"] {
        assert!(read(&at(fine)).is_ok(), "{fine}");
    }
    // A relative path belongs to the write folder.
    assert!(read("page.png").is_ok());
    let outside = at("outside/page.png");
    for bad in [
        outside.clone(),
        at("read/../outside/page.png"),
        "../outside/page.png".into(),
        format!(r"\\?\{outside}"),
        format!(r"\\localhost\{}", outside.replace(':', "$")),
        at("read/page.png:hidden"),
        at("read/page.png::$DATA"),
        "C:page.png".into(),
        "NUL".into(),
    ] {
        assert!(read(&bad).is_err(), "{bad}");
    }

    let mut save = |path: &str| {
        let params = json!({ "text": "a", "output_path": path });
        run_in(&mut agent, "export.docx", params)
    };
    assert!(save(&at("write/new/a.docx")).is_ok());
    for bad in ["read/a.docx", "outside/a.docx", "writer/a.docx"] {
        assert!(save(&at(bad)).is_err(), "{bad}");
        assert!(!dir.file(bad).exists());
    }

    // These save their result beside the picture, so the read folder is not enough.
    let mut turn = |path: &str| {
        let params = json!({ "path": path, "degrees": 90 });
        run_in(&mut agent, "image.rotate", params)
    };
    assert!(turn(&at("write/page.png")).is_ok());
    assert!(turn(&at("read/page.png")).is_err());
}

#[test]
fn results_without_a_folder_go_into_the_write_folder() {
    let dir = Folder::new("roots_default");
    let mut agent = agent(&dir);
    let write = dir.file("write").canonicalize().unwrap();
    let inside = |path: &serde_json::Value| {
        let path = Path::new(path.as_str().unwrap()).canonicalize().unwrap();
        assert!(path.starts_with(&write), "{}", path.display());
    };
    let filed = run_in(
        &mut agent,
        "organize.file",
        json!({ "title": "a", "text": "b" }),
    )
    .unwrap();
    inside(&filed["markdown_path"]);
    let wiki = json!({ "title": "a", "ocr_text": "b" });
    inside(&run_in(&mut agent, "wikicraft.publish", wiki).unwrap()["export_path"]);
    for app in ["photocraft.send", "lightcraft.send"] {
        let sent = run_in(
            &mut agent,
            app,
            json!({ "path": dir.file("read/page.png") }),
        )
        .unwrap();
        inside(&sent["staged_image_path"]);
        assert_eq!(sent["delivered_via"], "handoff-folder");
    }
}

#[test]
fn a_hot_folder_stays_inside() {
    let dir = Folder::new("roots_batch");
    let mut agent = agent(&dir);
    let mut batch = |inbox: &str, moves: bool, output: Option<&str>| {
        let output = output.map(|o| dir.file(o));
        let params = json!({ "inbox_dir": dir.file(inbox), "engine": "demo", "move_processed": moves, "output_dir": output });
        run_in(&mut agent, "batch.process_folder", params)
    };
    assert!(batch("outside", false, Some("write/out")).is_err());
    assert!(batch("read", true, Some("write/out")).is_err());
    assert!(batch("read", false, None).is_err());
    assert!(batch("read", false, Some("outside/out")).is_err());
    let report = batch("read", false, Some("write/out")).unwrap();
    assert_eq!(report["processed_count"], 1);
}

#[cfg(windows)]
#[test]
fn links_do_not_lead_out() {
    let dir = Folder::new("roots_links");
    let mut agent = agent(&dir);
    junction(&dir.file("read/way"), &dir.file("outside"));
    junction(&dir.file("write/way"), &dir.file("outside"));
    let other = image::GrayImage::from_pixel(70, 40, image::Luma([255]));
    other.save(dir.file("outside/other.png")).unwrap();
    std::fs::hard_link(dir.file("outside/other.png"), dir.file("write/twin.png")).unwrap();

    for path in ["read/way/page.png", "write/way/page.png", "write/twin.png"] {
        let params = json!({ "path": dir.file(path), "engine": "demo" });
        assert!(run_in(&mut agent, "ocr.process", params).is_err(), "{path}");
    }
    let params = json!({ "text": "a", "output_path": dir.file("write/way/a.docx") });
    assert!(run_in(&mut agent, "export.docx", params).is_err());

    // In a hot folder the file with the second name is an error, the others are read. Folders
    // for results that lead out are refused before anything is read.
    let params = json!({ "inbox_dir": dir.file("write"), "engine": "demo" });
    let report = run_in(&mut agent, "batch.process_folder", params.clone()).unwrap();
    assert_eq!(report["processed_count"], 1, "{report:#}");
    assert_eq!(report["failed_count"], 1, "{report:#}");
    page(&dir.file("write/next.png"));
    std::fs::remove_dir_all(dir.file("write/done")).unwrap();
    junction(&dir.file("write/done"), &dir.file("outside"));
    assert!(run_in(&mut agent, "batch.process_folder", params).is_err());
    assert!(!dir.file("outside/next.png").exists());

    // The archive has folders of its own, which may be links too.
    std::fs::create_dir_all(dir.file("write/archive/general")).unwrap();
    junction(
        &dir.file("write/archive/general/undated"),
        &dir.file("outside"),
    );
    assert!(run_in(
        &mut agent,
        "organize.file",
        json!({ "title": "a", "text": "b" })
    )
    .is_err());
}

#[test]
fn escl_addresses_stay_local() {
    let dir = Folder::new("roots_escl");
    let mut agent = agent(&dir);
    for bad in [
        "https://example.com/eSCL",
        "http://8.8.8.8:8080",
        "http://169.254.169.254/latest/meta-data",
        "http://user:pass@192.168.1.50:8080",
        "ftp://192.168.1.50/eSCL",
    ] {
        let err = run_in(
            &mut agent,
            "scan.escl_capabilities",
            json!({ "base_url": bad }),
        )
        .unwrap_err();
        assert!(err.contains("not allowed to reach"), "{bad}: {err}");
        let err_cap =
            run_in(&mut agent, "scan.escl_capture", json!({ "base_url": bad })).unwrap_err();
        assert!(err_cap.contains("not allowed to reach"), "{bad}: {err_cap}");
    }
}

#[test]
fn agent_corpus_stays_in_write_folder() {
    let dir = Folder::new("roots_corpus");
    for name in ["read", "write"] {
        std::fs::create_dir_all(dir.file(name)).unwrap();
    }
    page(&dir.file("read/page.png"));
    let roots = Roots::new(&[dir.file("read")], &[dir.file("write")]).unwrap();
    let mut engine = OcrCraftEngine::open_for_roots(roots).unwrap();
    let reg = run_in(
        &mut engine,
        "corpus.register",
        json!({
            "title": "Scoped Receipt",
            "source_path": dir.file("read/page.png"),
            "ocr_text": "Scoped agent corpus entry"
        }),
    )
    .unwrap();
    assert_eq!(reg["title"], "Scoped Receipt");
    assert!(dir.file("write/corpus/corpus.db").exists());
    let hits = run_in(&mut engine, "corpus.search", json!({ "query": "Scoped" })).unwrap();
    assert_eq!(hits["documents"].as_array().unwrap().len(), 1);
}
