//! Repair every picture in a folder. Originals are only read; results go to a subfolder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ocrcraft_core::{Command, CommandResult, OcrCraftEngine};

const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp"];
const WORK_DIR: &str = ".ocrcraft-working";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Negative {
    Colour,
    BlackWhite,
}

/// What to do with each picture, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairSteps {
    pub negative: Option<Negative>,
    pub fading: bool,
    pub dust: bool,
    pub grain: bool,
}

impl RepairSteps {
    pub fn is_empty(self) -> bool {
        self.negative.is_none() && !self.fading && !self.dust && !self.grain
    }

    /// Same steps, same folder: a stopped run can continue, and other steps never mix with it.
    fn folder_name(self) -> String {
        let mut name = "repaired".to_string();
        for (on, part) in [
            (self.negative == Some(Negative::Colour), "-colour-negative"),
            (self.negative == Some(Negative::BlackWhite), "-bw-negative"),
            (self.fading, "-fading"),
            (self.dust, "-dust"),
            (self.grain, "-grain"),
        ] {
            if on {
                name.push_str(part);
            }
        }
        name
    }

    fn commands(self) -> Vec<fn(String) -> Command> {
        let mut out: Vec<fn(String) -> Command> = Vec::new();
        match self.negative {
            Some(Negative::Colour) => out.push(|path| invert(path, "c41")),
            Some(Negative::BlackWhite) => out.push(|path| invert(path, "bw")),
            None => {}
        }
        if self.dust {
            out.push(despeckle);
        }
        if self.grain {
            out.push(reduce_grain);
        }
        if self.fading {
            out.push(restore_fading);
        }
        out
    }
}

pub fn invert(path: String, color_mode: &str) -> Command {
    Command::PhotoInvertNegative {
        path,
        color_mode: color_mode.to_string(),
        gamma: 1.0,
    }
}

pub fn despeckle(path: String) -> Command {
    Command::PhotoDespeckle { path, radius: 1 }
}

pub fn reduce_grain(path: String) -> Command {
    Command::PhotoReduceGrain {
        path,
        strength: "medium".to_string(),
    }
}

pub fn restore_fading(path: String) -> Command {
    Command::PhotoRestoreFading {
        path,
        strength: 0.8,
    }
}

#[derive(Debug, Default)]
pub struct RepairReport {
    pub output_dir: PathBuf,
    pub repaired: usize,
    /// Already there from an earlier run with the same steps.
    pub skipped: usize,
    pub failed: Vec<String>,
    pub stopped: bool,
}

/// Pictures directly in `folder`, each with the file name its result gets.
fn list_pictures(folder: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|p| p.is_file() && EXTENSIONS.contains(&extension(p).as_str()))
        .collect();
    files.sort();
    let mut same_stem: HashMap<String, usize> = HashMap::new();
    for file in &files {
        *same_stem.entry(stem(file).to_lowercase()).or_default() += 1;
    }
    Ok(files
        .into_iter()
        .map(|file| {
            let stem = stem(&file);
            // "a.jpg" and "a.tif" must not end up as the same result.
            let name = if same_stem.get(&stem.to_lowercase()).is_some_and(|n| *n > 1) {
                format!("{stem}.{}.png", extension(&file))
            } else {
                format!("{stem}.png")
            };
            (file, name)
        })
        .collect())
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// `progress` gets the number of finished pictures, the total and the current file name.
pub fn repair_folder(
    engine: &mut OcrCraftEngine,
    folder: &Path,
    steps: RepairSteps,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, usize, &str),
) -> Result<RepairReport, String> {
    let pictures = list_pictures(folder)?;
    if pictures.is_empty() {
        return Err(format!("No pictures in {}", folder.display()));
    }
    let output_dir = folder.join(steps.folder_name());
    let work_dir = output_dir.join(WORK_DIR);
    let mut report = RepairReport {
        output_dir: output_dir.clone(),
        ..RepairReport::default()
    };
    for (done, (source, name)) in pictures.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.stopped = true;
            break;
        }
        let label = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        progress(done, pictures.len(), &label);
        let target = output_dir.join(name);
        if target.exists() {
            report.skipped += 1;
            continue;
        }
        match repair_one(engine, source, &target, &work_dir, steps) {
            Ok(()) => report.repaired += 1,
            Err(err) => report.failed.push(format!("{label}: {err}")),
        }
        let _ = std::fs::remove_dir_all(&work_dir);
    }
    Ok(report)
}

/// The steps write next to their input, so they run on a copy. Only a finished picture is moved out.
fn repair_one(
    engine: &mut OcrCraftEngine,
    source: &Path,
    target: &Path,
    work_dir: &Path,
    steps: RepairSteps,
) -> Result<(), String> {
    std::fs::create_dir_all(work_dir).map_err(|e| e.to_string())?;
    let copy = work_dir.join(format!("picture.{}", extension(source)));
    std::fs::copy(source, &copy).map_err(|e| e.to_string())?;
    let mut current = copy.to_string_lossy().into_owned();
    for make in steps.commands() {
        match engine.dispatch(make(current)).map_err(|e| e.to_string())? {
            CommandResult::PhotoProcess(rep) => current = rep.output_path,
            _ => return Err("unexpected repair result".to_string()),
        }
    }
    std::fs::rename(&current, target).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FADING: RepairSteps = RepairSteps {
        negative: None,
        fading: true,
        dust: false,
        grain: false,
    };

    /// A folder with faded pictures; removed again when dropped.
    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str, files: &[&str]) -> Self {
            let dir =
                std::env::temp_dir().join(format!("ocrcraft_repair_{}_{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert!(std::fs::create_dir_all(&dir).is_ok());
            for file in files {
                let img = image::RgbImage::from_fn(64, 48, |x, _| {
                    image::Rgb([150 + x as u8, 100 + x as u8 / 2, 90 + x as u8 / 2])
                });
                assert!(img.save(dir.join(file)).is_ok());
            }
            Self(dir)
        }

        fn names(&self, sub: &str) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(self.0.join(sub))
                .into_iter()
                .flatten()
                .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn run(folder: &TestFolder, steps: RepairSteps) -> Result<RepairReport, String> {
        let mut engine = OcrCraftEngine::new().map_err(|e| e.to_string())?;
        repair_folder(
            &mut engine,
            &folder.0,
            steps,
            &AtomicBool::new(false),
            |_, _, _| {},
        )
    }

    #[test]
    fn originals_stay_untouched_and_results_are_repaired() -> Result<(), String> {
        let folder = TestFolder::new("originals", &["a.png", "a.tif", "b.png"]);
        let read = |name: &str| std::fs::read(folder.0.join(name)).map_err(|e| e.to_string());
        let before = [read("a.png")?, read("a.tif")?, read("b.png")?];
        let steps = RepairSteps {
            negative: Some(Negative::Colour),
            fading: true,
            dust: true,
            grain: true,
        };
        let report = run(&folder, steps)?;
        assert_eq!((report.repaired, report.failed.len()), (3, 0));
        assert_eq!([read("a.png")?, read("a.tif")?, read("b.png")?], before);
        let sub = "repaired-colour-negative-fading-dust-grain";
        assert_eq!(folder.names(""), ["a.png", "a.tif", "b.png", sub]);
        assert_eq!(folder.names(sub), ["a.png.png", "a.tif.png", "b.png"]);

        run(&folder, FADING)?;
        let result = image::open(folder.0.join("repaired-fading/b.png"))
            .map_err(|e| e.to_string())?
            .to_rgb8();
        let red: Vec<u8> = result.pixels().map(|p| p[0]).collect();
        let (low, high) = (red.iter().min(), red.iter().max());
        assert!(low < Some(&60) && high > Some(&230), "{low:?} {high:?}");
        Ok(())
    }

    #[test]
    fn a_broken_file_does_not_stop_the_rest() -> Result<(), String> {
        let folder = TestFolder::new("broken", &["a.png", "c.png"]);
        std::fs::write(folder.0.join("b.jpg"), b"not a picture").map_err(|e| e.to_string())?;
        std::fs::write(folder.0.join("notes.txt"), b"x").map_err(|e| e.to_string())?;
        let report = run(&folder, FADING)?;
        assert_eq!(report.repaired, 2);
        assert!(report.failed.len() == 1 && report.failed[0].starts_with("b.jpg: "));
        assert_eq!(folder.names("repaired-fading"), ["a.png", "c.png"]);
        Ok(())
    }

    #[test]
    fn a_stopped_run_continues_where_it_ended() -> Result<(), String> {
        let folder = TestFolder::new("stopped", &["a.png", "b.png", "c.png"]);
        let mut engine = OcrCraftEngine::new().map_err(|e| e.to_string())?;
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        let first = repair_folder(&mut engine, &folder.0, FADING, &cancel, |done, total, _| {
            seen.push((done, total));
            cancel.store(true, Ordering::Relaxed);
        })?;
        assert!(first.stopped);
        assert_eq!((first.repaired, seen), (1, vec![(0, 3)]));

        let second = run(&folder, FADING)?;
        assert_eq!((second.repaired, second.skipped), (2, 1));
        assert!(!second.stopped);
        Ok(())
    }
}
