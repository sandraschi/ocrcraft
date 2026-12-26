//! Watched folder on the Doc Scan page: new scans are read in the background, get a searchable
//! PDF and go into the Corpus Depot. The scans stay where they are.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;
use ocrcraft_core::batch::{process_files, BatchItemResult, BatchOptions};
use ocrcraft_core::folder_watch::FolderWatch;
use ocrcraft_core::OcrCraftEngine;

use crate::{open_worker_engine, ActiveView, BgResult, OcrCraftApp};

/// A scan must look the same twice, this far apart, before it is read.
const PAUSE: Duration = Duration::from_secs(2);
/// Reads on this computer. Scans must not go to a web service without being asked for.
const ENGINE: &str = "winrt";

#[derive(Default)]
pub struct WatchState {
    /// Messages of an earlier folder carry a lower number.
    run: u64,
    stop: Arc<AtomicBool>,
    retry: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    resumed: bool,
    reading: Option<String>,
    read: usize,
    last: Option<String>,
    failed: Vec<String>,
    problem: Option<String>,
}

pub enum WatchMsg {
    Reading(String),
    /// Finished; nothing if the same scan was read before.
    Done(Option<BatchItemResult>),
    Failed(Vec<String>),
    Problem(Option<String>),
}

struct Job {
    folder: PathBuf,
    state_file: PathBuf,
    /// Files that are there now count as old.
    fresh: bool,
    engine: &'static str,
    language: Option<String>,
    open_engine: fn() -> Result<OcrCraftEngine, String>,
    pause: Duration,
}

impl Job {
    fn run(&self, stop: &AtomicBool, retry: &AtomicBool, send: impl Fn(WatchMsg)) {
        let mut watch = if self.fresh {
            FolderWatch::start(&self.folder, &self.state_file)
        } else {
            FolderWatch::resume(&self.folder, &self.state_file)
        };
        let mut engine = None;
        let mut problem = None;
        let mut failed = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            let now = self.step(&mut watch, &mut engine, stop, retry, &send).err();
            if now != problem {
                problem.clone_from(&now);
                send(WatchMsg::Problem(now));
            }
            if watch.failed() != failed {
                failed = watch.failed();
                send(WatchMsg::Failed(failed.clone()));
            }
            let start = Instant::now();
            while start.elapsed() < self.pause && !stop.load(Ordering::Relaxed) {
                std::thread::sleep(self.pause.min(Duration::from_millis(100)));
            }
        }
    }

    fn step(
        &self,
        watch: &mut FolderWatch,
        engine: &mut Option<OcrCraftEngine>,
        stop: &AtomicBool,
        retry: &AtomicBool,
        send: &impl Fn(WatchMsg),
    ) -> Result<(), String> {
        if retry.swap(false, Ordering::Relaxed) {
            watch.retry_failed().map_err(|e| e.to_string())?;
        }
        for path in watch.poll().map_err(|e| e.to_string())? {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let engine = match engine {
                Some(engine) => engine,
                None => engine.insert((self.open_engine)()?),
            };
            send(WatchMsg::Reading(file_name(&path)));
            let options = BatchOptions {
                ocr_engine: self.engine,
                language: self.language.as_deref(),
                make_searchable_pdf: true,
                organize: true,
                done_dir: None,
            };
            let out = self.folder.join("processed");
            let result = process_files(engine, std::slice::from_ref(&path), &out, &options);
            let item = match result {
                Ok(report) => report.items.into_iter().next(),
                Err(err) => {
                    send(WatchMsg::Done(None));
                    return Err(err.to_string());
                }
            };
            // Without usable text it was not filed either.
            let failed = item.as_ref().is_some_and(|i| i.status != "ok");
            if failed && !path.exists() {
                // Taken away in the meantime, perhaps with the whole drive.
                send(WatchMsg::Done(None));
                continue;
            }
            send(WatchMsg::Done(item));
            watch.mark(&path, failed).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn state_file() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("ocrcraft").join("watch.json")
}

impl OcrCraftApp {
    pub(crate) fn draw_watch(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let mut on = self.prefs.watch_on;
            let hint = self.catalog.tr("ui.watch.hint").to_string();
            let check = ui.checkbox(&mut on, self.catalog.tr("ui.watch.on"));
            let mut choose = false;
            if check.on_hover_text(&hint).changed() {
                if !on {
                    self.stop_watch();
                    self.prefs.watch_on = false;
                    self.persist_prefs();
                } else if Path::new(&self.prefs.watch_folder).is_dir() {
                    self.watch_folder(ui.ctx(), PathBuf::from(&self.prefs.watch_folder));
                } else {
                    choose = true;
                }
            }
            if self.prefs.watch_on {
                let folder = egui::RichText::new(&self.prefs.watch_folder).monospace();
                ui.label(folder).on_hover_text(&hint);
                choose |= ui.button(self.catalog.tr("ui.watch.choose")).clicked();
            }
            if choose {
                let mut dialog = rfd::FileDialog::new();
                if !self.prefs.watch_folder.is_empty() {
                    dialog = dialog.set_directory(&self.prefs.watch_folder);
                }
                if let Some(folder) = dialog.pick_folder() {
                    self.watch_folder(ui.ctx(), folder);
                }
            }
        });
        if self.prefs.watch_on {
            ui.horizontal_wrapped(|ui| self.draw_watch_status(ui));
            if self.watch.read == 0 {
                ui.small(self.catalog.tr("ui.watch.hint"));
            }
        }
    }

    fn draw_watch_status(&mut self, ui: &mut egui::Ui) {
        let tr = |key| self.catalog.tr(key);
        if let Some(problem) = &self.watch.problem {
            let color = ui.visuals().error_fg_color;
            ui.colored_label(color, tr("ui.watch.problem"))
                .on_hover_text(problem);
        } else if let Some(name) = &self.watch.reading {
            ui.spinner();
            ui.label(format!("{}: {name}", tr("ui.watch.reading")));
        } else {
            ui.label(tr("ui.watch.waiting"));
        }
        if self.watch.read > 0 {
            ui.separator();
            let last = self.watch.last.as_deref().unwrap_or_default();
            ui.label(format!(
                "{}: {} ({last})",
                tr("ui.watch.read"),
                self.watch.read
            ));
            if ui.button(tr("ui.watch.depot")).clicked() {
                self.active_view = ActiveView::Corpus;
            }
        }
        if !self.watch.failed.is_empty() {
            ui.separator();
            let label = format!("{}: {}", tr("ui.watch.failed"), self.watch.failed.len());
            ui.colored_label(ui.visuals().error_fg_color, label)
                .on_hover_text(self.watch.failed.join("\n"));
            if ui.button(tr("ui.watch.retry")).clicked() {
                self.watch.retry.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Continue the watch of the last session.
    pub(crate) fn resume_watch(&mut self, ctx: &egui::Context) {
        if !std::mem::replace(&mut self.watch.resumed, true) && self.prefs.watch_on {
            let folder = PathBuf::from(&self.prefs.watch_folder);
            let job = self.watch_job(folder, false);
            self.start_watch(ctx, job);
        }
    }

    fn watch_folder(&mut self, ctx: &egui::Context, folder: PathBuf) {
        self.prefs.watch_folder = folder.to_string_lossy().into_owned();
        self.prefs.watch_on = true;
        self.persist_prefs();
        let job = self.watch_job(folder, true);
        self.start_watch(ctx, job);
    }

    fn watch_job(&self, folder: PathBuf, fresh: bool) -> Job {
        Job {
            folder,
            state_file: state_file(),
            fresh,
            engine: ENGINE,
            language: self.ocr_language(),
            open_engine: open_worker_engine,
            pause: PAUSE,
        }
    }

    fn start_watch(&mut self, ctx: &egui::Context, job: Job) {
        self.stop_watch();
        let previous = self.watch.worker.take();
        self.watch = WatchState {
            run: self.watch.run + 1,
            resumed: true,
            ..WatchState::default()
        };
        self.push_log("INFO", format!("Watching {}", job.folder.display()));
        let (stop, retry) = (self.watch.stop.clone(), self.watch.retry.clone());
        let (tx, ctx, run) = (self.bg_tx.clone(), ctx.clone(), self.watch.run);
        self.watch.worker = Some(std::thread::spawn(move || {
            // Two at a time could read the same scan twice.
            if let Some(previous) = previous {
                let _ = previous.join();
            }
            job.run(&stop, &retry, |msg| {
                let _ = tx.send(BgResult::Watch(run, msg));
                ctx.request_repaint();
            });
        }));
    }

    fn stop_watch(&mut self) {
        self.watch.stop.store(true, Ordering::Relaxed);
        self.watch.reading = None;
    }

    /// Let the scan being read finish before the window closes, but do not wait for long PDFs.
    pub(crate) fn finish_watch(&mut self) {
        self.stop_watch();
        let start = Instant::now();
        let busy = |w: &WatchState| w.worker.as_ref().is_some_and(|t| !t.is_finished());
        while busy(&self.watch) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(crate) fn watch_message(&mut self, run: u64, msg: WatchMsg) {
        if let WatchMsg::Done(Some(item)) = &msg {
            // Also counts for a folder that is no longer watched.
            self.corpus_changed();
            let name = file_name(Path::new(&item.source_file));
            match &item.error {
                Some(err) => self.push_log("ERR", format!("Watched folder: {name}: {err}")),
                None if item.status == "ok" => {
                    self.push_log("INFO", format!("Watched folder: {name} read"));
                }
                None => {}
            }
            for warning in &item.warnings {
                self.push_log("WARN", format!("Watched folder: {name}: {warning}"));
            }
        }
        if run != self.watch.run {
            return;
        }
        match msg {
            WatchMsg::Reading(name) => self.watch.reading = Some(name),
            WatchMsg::Done(item) => {
                self.watch.reading = None;
                if let Some(item) = item.filter(|i| i.status == "ok") {
                    self.watch.read += 1;
                    self.watch.last = Some(file_name(Path::new(&item.source_file)));
                }
            }
            WatchMsg::Failed(names) => self.watch.failed = names,
            WatchMsg::Problem(problem) => {
                if let Some(problem) = &problem {
                    self.push_log("ERR", format!("Watched folder: {problem}"));
                }
                self.watch.problem = problem;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppPrefs;
    use ocrcraft_core::CoreError;

    fn wait_for(app: &mut OcrCraftApp, done: impl Fn(&WatchState) -> bool) {
        for _ in 0..400 {
            app.poll_background(&egui::Context::default());
            if done(&app.watch) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(done(&app.watch), "{:?}", app.watch.problem);
    }

    #[test]
    fn a_new_scan_is_read_once_and_stays_where_it_is() -> Result<(), CoreError> {
        let mut app = OcrCraftApp::with_state(OcrCraftEngine::new()?, AppPrefs::default());
        let dir = std::env::temp_dir().join(format!("ocrcraft_watch_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("scans");
        assert!(std::fs::create_dir_all(&folder).is_ok());
        let picture = |name: &str, shade: u8| {
            let img = image::RgbImage::from_pixel(100, 60, image::Rgb([shade; 3]));
            assert!(img.save(folder.join(name)).is_ok());
        };
        picture("old.png", 10);
        // Neither the real depot nor the real settings.
        let job = Job {
            folder: folder.clone(),
            state_file: dir.join("watch.json"),
            fresh: true,
            engine: "demo",
            language: None,
            open_engine: || OcrCraftEngine::new().map_err(|e| e.to_string()),
            pause: Duration::from_millis(30),
        };
        app.start_watch(&egui::Context::default(), job);
        let state = dir.join("watch.json");
        wait_for(&mut app, |_| state.is_file());

        picture("new.png", 200);
        assert!(std::fs::write(folder.join("broken.pdf"), "no pdf").is_ok());
        wait_for(&mut app, |w| w.read == 1 && !w.failed.is_empty());
        assert_eq!(app.watch.failed, ["broken.pdf"]);
        assert_eq!(app.watch.last.as_deref(), Some("new.png"));

        // The same page once more under another name is not read again.
        assert!(std::fs::copy(folder.join("new.png"), folder.join("copy.png")).is_ok());
        picture("last.png", 100);
        wait_for(&mut app, |w| w.last.as_deref() == Some("last.png"));
        assert_eq!(app.watch.read, 2);
        for name in ["old.png", "new.png", "copy.png", "last.png", "broken.pdf"] {
            assert!(folder.join(name).is_file(), "{name}");
        }
        let pdfs = std::fs::read_dir(folder.join("processed").join("pdf"));
        assert_eq!(pdfs.map(|d| d.count()).ok(), Some(2));

        app.finish_watch();
        assert!(app.watch.worker.as_ref().is_some_and(|w| w.is_finished()));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
