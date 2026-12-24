use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::organizer::organize_and_file;
use crate::pdf::create_searchable_pdf;
use crate::{Command, CommandResult, CoreError, OcrCraftEngine};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemResult {
    pub source_file: String,
    pub status: String,
    pub engine_used: Option<String>,
    pub searchable_pdf: Option<String>,
    pub organized_markdown: Option<String>,
    pub moved_to: Option<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchReport {
    pub inbox_dir: String,
    pub output_dir: String,
    pub processed_count: usize,
    pub failed_count: usize,
    pub skipped_count: usize,
    pub items: Vec<BatchItemResult>,
}

fn is_supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "webp" | "pdf"
            )
        })
}

fn allocate_unique_file(dir: &Path, file_name: &str) -> PathBuf {
    let p = Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("scan");
    let ext = p.extension().and_then(|e| e.to_str());
    let mut counter: u32 = 1;
    loop {
        let name = match (counter, ext) {
            (1, Some(e)) => format!("{stem}.{e}"),
            (1, None) => stem.to_string(),
            (n, Some(e)) => format!("{stem}_{n}.{e}"),
            (n, None) => format!("{stem}_{n}"),
        };
        let cand = dir.join(name);
        if !cand.exists() {
            return cand;
        }
        counter = counter.saturating_add(1);
    }
}

pub fn process_hot_folder(
    engine: &mut OcrCraftEngine,
    inbox_dir: &str,
    output_dir: Option<&str>,
    ocr_engine: &str,
    make_searchable_pdf: bool,
    organize: bool,
    move_processed: bool,
) -> Result<BatchReport, CoreError> {
    let trimmed = inbox_dir.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(CoreError::InvalidParameter(
            "inbox_dir must be non-empty and must not contain '..'".to_string(),
        ));
    }
    let inbox = PathBuf::from(trimmed);
    if !inbox.is_dir() {
        return Err(CoreError::NotFound(format!(
            "inbox directory not found: {trimmed}"
        )));
    }

    let out_root = match output_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw.contains("..") {
                return Err(CoreError::InvalidParameter(
                    "output_dir must not contain '..'".to_string(),
                ));
            }
            PathBuf::from(raw)
        }
        None => inbox.join("processed"),
    };
    std::fs::create_dir_all(&out_root)
        .map_err(|e| CoreError::Processing(format!("failed creating batch output dir: {e}")))?;

    let mut entries: Vec<PathBuf> = std::fs::read_dir(&inbox)
        .map_err(|e| CoreError::Processing(format!("failed reading inbox dir: {e}")))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();

    let mut items = Vec::new();
    let mut processed_count = 0usize;
    let mut failed_count = 0usize;
    let mut skipped_count = 0usize;

    for path in entries {
        if !path.is_file() {
            continue;
        }
        if !is_supported_extension(&path) {
            skipped_count += 1;
            continue;
        }
        let path_str = path.to_string_lossy().into_owned();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("document")
            .to_string();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("scan.png")
            .to_string();

        let ocr_res = engine.dispatch(Command::OcrProcess {
            path: path_str.clone(),
            engine: ocr_engine.to_string(),
        });

        match ocr_res {
            Ok(CommandResult::Ocr {
                engine: used_eng,
                text,
                words,
                ..
            }) => {
                let is_pdf = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));

                let mut warnings = Vec::new();
                let mut searchable_pdf = None;
                if make_searchable_pdf && !is_pdf {
                    let pdf_dir = out_root.join("pdf");
                    if let Err(err) = std::fs::create_dir_all(&pdf_dir) {
                        warnings.push(format!("failed creating pdf dir: {err}"));
                    } else {
                        let pdf_out = allocate_unique_file(&pdf_dir, &format!("{stem}.pdf"));
                        match create_searchable_pdf(
                            &path_str,
                            &pdf_out.to_string_lossy(),
                            &words,
                            &text,
                        ) {
                            Ok(rep) => searchable_pdf = Some(rep.output_path),
                            Err(err) => warnings.push(format!("searchable pdf failed: {err}")),
                        }
                    }
                }

                let mut organized_markdown = None;
                if organize {
                    let archive_dir = out_root.join("archive");
                    match organize_and_file(
                        &stem,
                        &text,
                        Some(&path_str),
                        Some(&archive_dir.to_string_lossy()),
                    ) {
                        Ok(org) => {
                            if let Err(err) = engine.dispatch(Command::CorpusRegister {
                                title: stem.clone(),
                                source_path: org
                                    .copied_source
                                    .clone()
                                    .unwrap_or_else(|| path_str.clone()),
                                ocr_text: text.clone(),
                                engine: used_eng.clone(),
                                tags: org.classification.suggested_tags.clone(),
                            }) {
                                warnings.push(format!("corpus register failed: {err}"));
                            }
                            organized_markdown = Some(org.markdown_path);
                        }
                        Err(err) => warnings.push(format!("organize_and_file failed: {err}")),
                    }
                }

                let mut moved_to = None;
                if move_processed {
                    let done_dir = inbox.join("done");
                    match std::fs::create_dir_all(&done_dir) {
                        Ok(()) => {
                            let target = allocate_unique_file(&done_dir, &file_name);
                            match std::fs::rename(&path, &target) {
                                Ok(()) => moved_to = Some(target.to_string_lossy().into_owned()),
                                Err(err) => warnings.push(format!("move to done failed: {err}")),
                            }
                        }
                        Err(err) => warnings.push(format!("failed creating done dir: {err}")),
                    }
                }

                processed_count += 1;
                items.push(BatchItemResult {
                    source_file: path_str,
                    status: "ok".to_string(),
                    engine_used: Some(used_eng),
                    searchable_pdf,
                    organized_markdown,
                    moved_to,
                    warnings,
                    error: None,
                });
            }
            Ok(_) => {
                skipped_count += 1;
            }
            Err(err) => {
                failed_count += 1;
                items.push(BatchItemResult {
                    source_file: path_str,
                    status: "error".to_string(),
                    engine_used: None,
                    searchable_pdf: None,
                    organized_markdown: None,
                    moved_to: None,
                    warnings: Vec::new(),
                    error: Some(err.to_string()),
                });
            }
        }
    }

    Ok(BatchReport {
        inbox_dir: inbox.to_string_lossy().into_owned(),
        output_dir: out_root.to_string_lossy().into_owned(),
        processed_count,
        failed_count,
        skipped_count,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn batch_process_folder_handles_images_creates_pdfs_organizes_and_moves_to_done(
    ) -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_batch_ok_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);

        assert!(RgbImage::from_pixel(100, 60, Rgb([255, 255, 255]))
            .save(dir.join("invoice_01.png"))
            .is_ok());
        assert!(RgbImage::from_pixel(100, 60, Rgb([240, 240, 240]))
            .save(dir.join("receipt_02.png"))
            .is_ok());
        let _ = std::fs::write(dir.join("notes.txt"), "skip me");

        let mut eng = OcrCraftEngine::new()?;
        let rep = process_hot_folder(
            &mut eng,
            &dir.to_string_lossy(),
            None,
            "demo",
            true,
            true,
            true,
        )?;
        assert_eq!(rep.processed_count, 2);
        assert_eq!(rep.failed_count, 0);
        assert_eq!(rep.skipped_count, 1);
        for item in &rep.items {
            assert_eq!(item.status, "ok");
            assert!(item
                .searchable_pdf
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file()));
            assert!(item
                .organized_markdown
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file()));
            assert!(item
                .moved_to
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file()));
        }

        // Second run must be idempotent (0 new files to process)
        let rep2 = process_hot_folder(
            &mut eng,
            &dir.to_string_lossy(),
            None,
            "demo",
            true,
            true,
            true,
        )?;
        assert_eq!(rep2.processed_count, 0);
        assert_eq!(rep2.skipped_count, 1);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn batch_process_folder_never_overwrites_colliding_done_files() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_batch_col_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("done"));
        let _ = std::fs::write(dir.join("done").join("scan.png"), b"existing");
        assert!(RgbImage::from_pixel(64, 64, Rgb([255, 255, 255]))
            .save(dir.join("scan.png"))
            .is_ok());

        let mut eng = OcrCraftEngine::new()?;
        let rep = process_hot_folder(
            &mut eng,
            &dir.to_string_lossy(),
            None,
            "demo",
            false,
            false,
            true,
        )?;
        assert_eq!(rep.processed_count, 1);
        assert_eq!(
            std::fs::read(dir.join("done").join("scan.png"))
                .ok()
                .as_deref(),
            Some(b"existing".as_slice())
        );
        assert!(dir.join("done").join("scan_2.png").is_file());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn batch_process_folder_rejects_missing_and_traversal_paths() -> Result<(), CoreError> {
        let mut eng = OcrCraftEngine::new()?;
        let e1 = process_hot_folder(&mut eng, "../escape", None, "demo", false, false, false);
        assert!(matches!(e1, Err(CoreError::InvalidParameter(_))));
        let e2 = process_hot_folder(
            &mut eng,
            "definitely_missing_inbox_99999",
            None,
            "demo",
            false,
            false,
            false,
        );
        assert!(matches!(e2, Err(CoreError::NotFound(_))));
        Ok(())
    }
}
