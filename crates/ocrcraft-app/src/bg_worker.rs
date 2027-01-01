use std::path::PathBuf;
use std::sync::atomic::Ordering;

use eframe::egui;
use ocrcraft_core::{Command, CommandResult};

use crate::llm_chat::{list_ollama_models, stream_ollama_chat, ChatMessage};
use crate::scan_desk::{PageCard, ScanDesk};
use crate::{open_worker_engine, upright_copy, upright_folder, BgResult, OcrCraftApp};

impl OcrCraftApp {
    pub(crate) fn spawn_chat_message(&mut self, ctx: &egui::Context, prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() || self.chat_dock.streaming {
            return;
        }
        let doc_context = self
            .pile()
            .active()
            .map(|p| p.ocr_text.clone())
            .unwrap_or_default();
        let history = self.chat_dock.messages.clone();
        self.chat_dock.messages.push(ChatMessage {
            role: "user".to_string(),
            content: trimmed.clone(),
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
        });
        self.chat_dock.streaming = true;
        self.chat_dock.streaming_buf.clear();
        self.chat_dock.last_error = None;
        self.chat_dock.cancel.store(false, Ordering::Relaxed);

        let host = self.prefs.ollama_host.clone();
        let model = self.prefs.ollama_model.clone();
        let personality = self.chat_dock.personality;
        let cancel = self.chat_dock.cancel.clone();
        self.push_log(
            "INFO",
            format!("Chat ({}) -> {model}: {trimmed}", personality.label()),
        );
        let tx = self.bg_tx.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = stream_ollama_chat(
                &host,
                &model,
                personality,
                &doc_context,
                &history,
                &trimmed,
                cancel,
                |chunk| {
                    let _ = tx.send(BgResult::ChatChunk(chunk.to_string()));
                    repaint_ctx.request_repaint();
                },
            );
            let _ = tx.send(BgResult::ChatDone(res));
            repaint_ctx.request_repaint();
        });
    }

    pub(crate) fn spawn_test_ollama(&mut self) {
        let host = self.prefs.ollama_host.clone();
        self.busy_label = Some(format!("Probing Ollama at {host}..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = list_ollama_models(&host);
            let _ = tx.send(BgResult::OllamaModels(res));
        });
    }

    pub(crate) fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgResult::StartupProbe {
                    avail_engines,
                    languages,
                    scanner_count,
                    corpus_count,
                } => {
                    self.ocr_languages = languages;
                    self.cached_avail_engines = avail_engines;
                    self.scanner_count = scanner_count;
                    self.cached_corpus_count = corpus_count;
                    self.probe_done = true;
                }
                BgResult::OcrDone {
                    page_id,
                    upright,
                    res,
                } => {
                    self.ocr_pending = self.ocr_pending.saturating_sub(1);
                    if self.ocr_pending == 0 && !self.scanning {
                        self.busy_label = None;
                    }
                    match res {
                        Ok(CommandResult::Ocr {
                            text,
                            engine,
                            words,
                            source_path,
                            readable,
                            warnings,
                            ..
                        }) => {
                            let count = words.len();
                            let mut name = String::new();
                            if let Some(p) = self
                                .piles
                                .iter_mut()
                                .flat_map(|pile| pile.pages.iter_mut())
                                .find(|p| p.id == page_id)
                            {
                                // Places only fit the picture that was read.
                                let same = p.path_or_label() == source_path;
                                let words = if same { words } else { Vec::new() };
                                p.set_text(text, words, engine.clone());
                                p.notes.clone_from(&warnings);
                                if let (true, Some(file)) = (same, upright) {
                                    p.texture = Self::load_texture(ctx, &file, p.id);
                                    p.file_path = Some(file);
                                }
                                name.clone_from(&p.label);
                            }
                            for warning in &warnings {
                                self.push_log("WARN", format!("{name}: {warning}"));
                            }
                            if readable {
                                self.last_status =
                                    format!("OCR complete via {engine} ({count} words)");
                            }
                        }
                        Err(err) => self.push_log("ERR", err),
                        Ok(_) => {}
                    }
                }
                BgResult::ScanDone { desk, res } => {
                    self.scanning = false;
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::ScanCapture(rep)) => {
                            let mut new_pages = Vec::new();
                            for f in &rep.files {
                                if desk.splits_spreads(&self.prefs) {
                                    match self.split_spread_paths(f) {
                                        Ok(halves) => {
                                            new_pages.extend(halves);
                                            continue;
                                        }
                                        Err(err) => self.push_log(
                                            "WARN",
                                            format!("Auto-split failed for {f}: {err}"),
                                        ),
                                    }
                                }
                                new_pages.push(PathBuf::from(f));
                            }
                            let added_count = new_pages.len();
                            let first_new_id = self.next_page_id;
                            for page in new_pages {
                                self.add_page_from_path(ctx, desk, page);
                            }
                            let warn_suffix = if rep.warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", rep.warnings.join("; "))
                            };
                            if added_count == 0 {
                                self.push_log(
                                    "WARN",
                                    format!(
                                        "Scan finished with 0 files reported in {}{}",
                                        rep.output_dir, warn_suffix
                                    ),
                                );
                            } else {
                                self.show_welcome = false;
                                self.show_desk(desk);
                                self.push_log(
                                    "INFO",
                                    format!(
                                        "Scanned {} page(s) ({}, duplex={}) -> {}{}",
                                        added_count,
                                        rep.source,
                                        rep.duplex,
                                        rep.output_dir,
                                        warn_suffix
                                    ),
                                );
                                if self.prefs.auto_ocr_after_scan && desk.reads_text() {
                                    self.spawn_ocr(desk, |p| p.id >= first_new_id);
                                }
                            }
                        }
                        Err(err) => self.push_log("ERR", format!("Scan failed: {err}")),
                        Ok(_) => {}
                    }
                }
                BgResult::PhotocopyDone(res) => {
                    self.scanning = false;
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Photocopy(rep)) => {
                            for f in &rep.files {
                                self.add_page_from_path(ctx, ScanDesk::Doc, PathBuf::from(f));
                            }
                            if !rep.files.is_empty() {
                                self.show_welcome = false;
                                self.show_desk(ScanDesk::Doc);
                            }
                            let warn_suffix = if rep.warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", rep.warnings.join("; "))
                            };
                            self.push_log(
                                "INFO",
                                format!(
                                    "Photocopy: scanned {} page(s), started {} print job(s){}",
                                    rep.files.len(),
                                    rep.jobs_started,
                                    warn_suffix
                                ),
                            );
                        }
                        Err(err) => self.push_log("ERR", format!("Photocopy failed: {err}")),
                        Ok(_) => {}
                    }
                }
                BgResult::PhotoDone { page_id, res } => self.photo_done(ctx, page_id, res),
                BgResult::FolderProgress(done, total, name) => {
                    self.photo.folder_progress = Some((done, total, name));
                }
                BgResult::FolderDone(res) => self.folder_done(res),
                BgResult::Pdf(file_no, msg) => self.pdf_message(ctx, file_no, msg),
                BgResult::BatchDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::Batch(rep)) => {
                            self.corpus_changed();
                            for item in rep.items.iter().filter(|i| i.status != "ok") {
                                let why = item.error.iter().chain(&item.warnings);
                                let why: Vec<&str> = why.map(String::as_str).collect();
                                let line = format!("{}: {}", item.source_file, why.join("; "));
                                self.push_log("WARN", line);
                            }
                            self.last_status = format!(
                                "Hot Folder: {} processed, {} without usable text (left in the folder), {} failed, {} skipped -> {}",
                                rep.processed_count,
                                rep.review_count,
                                rep.failed_count,
                                rep.skipped_count,
                                rep.output_dir
                            );
                        }
                        Err(err) => self.last_status = err,
                        Ok(_) => {}
                    }
                }
                BgResult::PagesOpened { desk, stem, res } => {
                    self.busy_label = None;
                    match res {
                        Ok(rendered_pages) => {
                            let count = rendered_pages.len();
                            for (idx, png_path) in rendered_pages.into_iter().enumerate() {
                                let mut card = self.new_card(ctx, png_path);
                                if count > 1 {
                                    card.label = format!("{stem} p.{}", idx + 1);
                                }
                                self.piles[desk.index()].push(card);
                            }
                            self.last_status = format!("Opened {count} page(s) of {stem}");
                        }
                        Err(err) => self.push_log("ERR", format!("{stem}: {err}")),
                    }
                }
                BgResult::Check(msg) => self.finish_check(msg),
                BgResult::Watch(run, msg) => self.watch_message(run, msg),
                BgResult::MultiPdfDone(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(CommandResult::SearchablePdf(rep)) => {
                            self.push_log(
                                "INFO",
                                format!(
                                    "Searchable PDF ({} page(s), {} spans) -> {}",
                                    rep.page_count, rep.aligned_spans, rep.output_path
                                ),
                            );
                        }
                        Err(err) => self.push_log("ERR", err),
                        Ok(_) => {}
                    }
                }
                BgResult::OllamaModels(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(models) => {
                            let count = models.len();
                            self.ollama_models = models;
                            self.push_log("INFO", format!("Ollama connected: {count} model(s)"));
                        }
                        Err(err) => self.push_log("ERR", err),
                    }
                }
                BgResult::ChatChunk(chunk) => {
                    self.chat_dock.push_stream_chunk(&chunk);
                }
                BgResult::ChatDone(res) => match res {
                    Ok(()) => {
                        self.chat_dock.finish_stream(None);
                        self.push_log("INFO", "AI Chat stream finished");
                    }
                    Err(err) => {
                        self.chat_dock.finish_stream(Some(err.clone()));
                        self.push_log("ERR", err);
                    }
                },
            }
        }
        if self.busy_label.is_some()
            || self.scanning
            || self.ocr_pending > 0
            || self.photo.busy
            || self.pdf.busy()
            || self.photo.folder_progress.is_some()
            || self.chat_dock.streaming
        {
            ctx.request_repaint();
        }
    }

    pub(crate) fn spawn_ocr_active_page(&mut self) {
        if let Some(id) = self.pile().active().map(|p| p.id) {
            self.spawn_ocr(self.desk, |p| p.id == id);
        }
    }

    /// Read the text of the chosen pages, one after the other, in the background.
    pub(crate) fn spawn_ocr(&mut self, desk: ScanDesk, choose: impl Fn(&PageCard) -> bool) {
        let jobs: Vec<(u64, String)> = self.piles[desk.index()]
            .pages
            .iter()
            .filter(|p| choose(p))
            .map(|p| (p.id, p.path_or_label()))
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.ocr_pending += jobs.len();
        let engine_name = self.selected_engine.clone();
        let language = self.ocr_language();
        self.busy_label = Some(format!("Running OCR ({engine_name})..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            for (page_id, path) in jobs {
                let command = Command::OcrProcess {
                    path,
                    engine: engine_name.clone(),
                    language: language.clone(),
                };
                let mut res = open_worker_engine()
                    .and_then(|mut eng| eng.dispatch(command).map_err(|e| e.to_string()));
                let upright = match &mut res {
                    Ok(done) => match upright_copy(done, &upright_folder(), page_id) {
                        Ok(copy) => copy,
                        Err(err) => {
                            res = Err(err);
                            None
                        }
                    },
                    Err(_) => None,
                };
                let _ = tx.send(BgResult::OcrDone {
                    page_id,
                    upright,
                    res,
                });
            }
        });
    }
}
