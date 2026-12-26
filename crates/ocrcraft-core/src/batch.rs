use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::document::read_document;
use crate::organizer::organize_and_file;
use crate::paths::plain_path;
use crate::pdf::create_multipage_searchable_pdf;
use crate::{Command, CoreError, OcrCraftEngine};

fn content_fingerprint(path: &Path) -> Result<String, CoreError> {
    let bytes = std::fs::read(path)
        .map_err(|e| CoreError::Processing(format!("failed reading file for fingerprint: {e}")))?;
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in &bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Ok(format!("{hash:016x}:{}", bytes.len()))
}

fn load_processed_hashes(manifest: &Path) -> HashSet<String> {
    std::fs::read_to_string(manifest)
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn save_processed_hashes(manifest: &Path, hashes: &HashSet<String>) {
    let mut sorted: Vec<&String> = hashes.iter().collect();
    sorted.sort();
    let body = sorted
        .into_iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(manifest, body);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemResult {
    pub source_file: String,
    /// "ok", "needs_review" (read, but without usable text; the file was left alone) or "error".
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
    /// Files without usable text. Nothing was filed or moved for them.
    pub review_count: usize,
    pub failed_count: usize,
    pub skipped_count: usize,
    pub items: Vec<BatchItemResult>,
}

pub(crate) fn is_supported_extension(path: &Path) -> bool {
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

/// What to do with each file of a batch.
pub struct BatchOptions<'a> {
    pub ocr_engine: &'a str,
    pub language: Option<&'a str>,
    pub make_searchable_pdf: bool,
    pub organize: bool,
    /// Finished files are moved here; without it they stay where they are.
    pub done_dir: Option<PathBuf>,
}

#[allow(clippy::too_many_arguments)]
pub fn process_hot_folder(
    engine: &mut OcrCraftEngine,
    inbox_dir: &str,
    output_dir: Option<&str>,
    ocr_engine: &str,
    language: Option<&str>,
    make_searchable_pdf: bool,
    organize: bool,
    move_processed: bool,
) -> Result<BatchReport, CoreError> {
    let trimmed = plain_path(inbox_dir, "inbox_dir")?;
    let inbox = PathBuf::from(trimmed);
    if !inbox.is_dir() {
        return Err(CoreError::NotFound(format!(
            "inbox directory not found: {trimmed}"
        )));
    }

    let out_root = match output_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => PathBuf::from(plain_path(raw, "output_dir")?),
        None => inbox.join("processed"),
    };
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&inbox)
        .map_err(|e| CoreError::Processing(format!("failed reading inbox dir: {e}")))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();

    let options = BatchOptions {
        ocr_engine,
        language,
        make_searchable_pdf,
        organize,
        done_dir: move_processed.then(|| inbox.join("done")),
    };
    let mut report = process_files(engine, &entries, &out_root, &options)?;
    report.inbox_dir = inbox.to_string_lossy().into_owned();
    Ok(report)
}

/// Read the given files. Files whose content was read into `out_root` before are skipped.
pub fn process_files(
    engine: &mut OcrCraftEngine,
    files: &[PathBuf],
    out_root: &Path,
    options: &BatchOptions,
) -> Result<BatchReport, CoreError> {
    let manifest_path = out_root.join(".ocrcraft_processed_hashes.txt");
    if let Some(roots) = engine.roots() {
        // Any of these could be a link that leads out.
        let (pdf, archive) = (out_root.join("pdf"), out_root.join("archive"));
        let fixed = [out_root, &manifest_path, &pdf, &archive];
        for path in fixed.into_iter().chain(options.done_dir.as_deref()) {
            roots.may_write(&path.to_string_lossy())?;
        }
    }
    std::fs::create_dir_all(out_root)
        .map_err(|e| CoreError::Processing(format!("failed creating batch output dir: {e}")))?;

    let mut processed_hashes = load_processed_hashes(&manifest_path);

    let mut items = Vec::new();
    let mut processed_count = 0usize;
    let mut review_count = 0usize;
    let mut failed_count = 0usize;
    let mut skipped_count = 0usize;

    for path in files {
        if !path.is_file() {
            continue;
        }
        if !is_supported_extension(path) {
            skipped_count += 1;
            continue;
        }
        let fp = content_fingerprint(path).ok();
        if let Some(ref f) = fp {
            if processed_hashes.contains(f) {
                skipped_count += 1;
                continue;
            }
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

        let read = engine
            .roots()
            .map_or(Ok(()), |roots| roots.may_read(&path_str).map(|_| ()))
            .and_then(|()| read_document(path, options.ocr_engine, options.language));
        match read {
            // Filing noise as if it were the document would hide it for good.
            Ok(read) if !read.is_readable() => {
                review_count += 1;
                items.push(BatchItemResult {
                    source_file: path_str,
                    status: "needs_review".to_string(),
                    engine_used: Some(read.engine),
                    searchable_pdf: None,
                    organized_markdown: None,
                    moved_to: None,
                    warnings: read.warnings,
                    error: None,
                });
            }
            Ok(read) => {
                let text = read.text();
                let used_eng = read.engine.clone();
                let mut warnings = read.warnings.clone();
                let mut searchable_pdf = None;
                if options.make_searchable_pdf {
                    let pdf_dir = out_root.join("pdf");
                    if let Err(err) = std::fs::create_dir_all(&pdf_dir) {
                        warnings.push(format!("failed creating pdf dir: {err}"));
                    } else {
                        let pdf_out = allocate_unique_file(&pdf_dir, &format!("{stem}.pdf"));
                        let pages = read.pdf_pages();
                        match create_multipage_searchable_pdf(&pages, &pdf_out.to_string_lossy()) {
                            Ok(rep) => searchable_pdf = Some(rep.output_path),
                            Err(err) => warnings.push(format!("searchable pdf failed: {err}")),
                        }
                    }
                }

                let mut organized_markdown = None;
                if options.organize {
                    let archive_dir = out_root.join("archive");
                    match organize_and_file(
                        &stem,
                        &text,
                        Some(&path_str),
                        Some(&archive_dir.to_string_lossy()),
                        engine.roots(),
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
                if let Some(done_dir) = &options.done_dir {
                    match std::fs::create_dir_all(done_dir) {
                        Ok(()) => {
                            let target = allocate_unique_file(done_dir, &file_name);
                            match std::fs::rename(path, &target) {
                                Ok(()) => moved_to = Some(target.to_string_lossy().into_owned()),
                                Err(err) => warnings.push(format!("move to done failed: {err}")),
                            }
                        }
                        Err(err) => warnings.push(format!("failed creating done dir: {err}")),
                    }
                }

                if let Some(f) = fp {
                    processed_hashes.insert(f);
                    save_processed_hashes(&manifest_path, &processed_hashes);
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
        inbox_dir: String::new(),
        output_dir: out_root.to_string_lossy().into_owned(),
        processed_count,
        review_count,
        failed_count,
        skipped_count,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CommandResult;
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
            None,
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
            None,
            true,
            true,
            true,
        )?;
        assert_eq!(rep2.processed_count, 0);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn hot_folder_builds_searchable_pdf_for_pdf_input_and_skips_duplicates_on_repeat_run(
    ) -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_h1h2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;

        let tmp_img = dir.join("_seed.png");
        assert!(RgbImage::from_pixel(100, 60, Rgb([255, 255, 255]))
            .save(&tmp_img)
            .is_ok());
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox)
            .map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;
        let pdf_in = inbox.join("scan.pdf");
        let mut eng = OcrCraftEngine::new()?;
        eng.dispatch(Command::PdfCreateSearchable {
            image_path: tmp_img.to_string_lossy().into_owned(),
            output_path: pdf_in.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
            language: None,
            overwrite: false,
        })?;

        // Run 1 with move_processed = false: PDF gets a searchable PDF + 1 corpus entry
        let r1 = process_hot_folder(
            &mut eng,
            &inbox.to_string_lossy(),
            None,
            "demo",
            None,
            true,
            true,
            false,
        )?;
        assert_eq!(r1.processed_count, 1);
        assert!(
            r1.items[0]
                .searchable_pdf
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file()),
            "PDF input in hot folder must produce a searchable PDF"
        );
        let count_after_1 = match eng.dispatch(Command::CorpusList)? {
            CommandResult::CorpusItems { documents } => documents.len(),
            _ => 0,
        };
        assert_eq!(count_after_1, 1);

        // Run 2 with move_processed = false: identical file is skipped, no duplicate corpus entry
        let r2 = process_hot_folder(
            &mut eng,
            &inbox.to_string_lossy(),
            None,
            "demo",
            None,
            true,
            true,
            false,
        )?;
        assert_eq!(r2.processed_count, 0);
        assert_eq!(r2.skipped_count, 1);
        let count_after_2 = match eng.dispatch(Command::CorpusList)? {
            CommandResult::CorpusItems { documents } => documents.len(),
            _ => 0,
        };
        assert_eq!(count_after_2, 1);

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
            None,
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
        let e1 = process_hot_folder(
            &mut eng,
            "../escape",
            None,
            "demo",
            None,
            false,
            false,
            false,
        );
        assert!(matches!(e1, Err(CoreError::InvalidParameter(_))));
        let e2 = process_hot_folder(
            &mut eng,
            "definitely_missing_inbox_99999",
            None,
            "demo",
            None,
            false,
            false,
            false,
        );
        assert!(matches!(e2, Err(CoreError::NotFound(_))));
        Ok(())
    }
}
