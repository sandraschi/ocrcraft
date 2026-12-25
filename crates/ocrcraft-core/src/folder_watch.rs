//! Notices new scans in a folder. Files that are there when watching starts are left alone. What
//! was seen is kept in a small file, so scans that arrive while the app is closed are found later.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::batch::is_supported_extension;
use crate::CoreError;

/// A file with the same name but another size or time is a new scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    size: u64,
    modified_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Seen {
    stamp: Stamp,
    #[serde(default)]
    failed: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    folder: PathBuf,
    files: BTreeMap<String, Seen>,
}

pub struct FolderWatch {
    state_file: PathBuf,
    state: State,
    /// The files that were there at the start are known.
    started: bool,
    /// New files and how they looked last time.
    waiting: HashMap<String, Stamp>,
}

impl FolderWatch {
    /// Continue watching a folder, or start if it was not watched before.
    pub fn resume(folder: &Path, state_file: &Path) -> Self {
        let known = std::fs::read_to_string(state_file)
            .ok()
            .and_then(|raw| serde_json::from_str::<State>(&raw).ok())
            .filter(|state| state.folder == folder);
        Self {
            state_file: state_file.to_path_buf(),
            started: known.is_some(),
            state: known.unwrap_or_else(|| State {
                folder: folder.to_path_buf(),
                files: BTreeMap::new(),
            }),
            waiting: HashMap::new(),
        }
    }

    /// Start anew: everything in the folder now counts as old.
    pub fn start(folder: &Path, state_file: &Path) -> Self {
        let mut watch = Self::resume(folder, state_file);
        watch.started = false;
        watch.state.files.clear();
        watch
    }

    /// Look into the folder. Returns new scans, oldest first, once they no longer change.
    /// A scan is returned again until it is marked.
    pub fn poll(&mut self) -> Result<Vec<PathBuf>, CoreError> {
        let files = list_scans(&self.state.folder)?;
        if !self.started {
            for (name, stamp) in files {
                let failed = false;
                self.state.files.insert(name, Seen { stamp, failed });
            }
            self.save()?;
            self.started = true;
            return Ok(Vec::new());
        }

        let mut waiting = HashMap::new();
        let mut ready = Vec::new();
        for (name, stamp) in files {
            if self
                .state
                .files
                .get(&name)
                .is_some_and(|s| s.stamp == stamp)
            {
                continue;
            }
            let path = self.state.folder.join(&name);
            let unchanged = self.waiting.get(&name) == Some(&stamp);
            if unchanged && stamp.size > 0 && is_complete(&path) {
                ready.push((stamp.modified_ms, path));
            }
            waiting.insert(name, stamp);
        }
        self.waiting = waiting;
        ready.sort();
        Ok(ready.into_iter().map(|(_, path)| path).collect())
    }

    /// Remember that a scan returned by `poll` was dealt with.
    pub fn mark(&mut self, path: &Path, failed: bool) -> Result<(), CoreError> {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if let Some(stamp) = self.waiting.remove(name) {
            let seen = Seen { stamp, failed };
            self.state.files.insert(name.to_string(), seen);
        }
        self.save()
    }

    /// Names of the scans that could not be read.
    pub fn failed(&self) -> Vec<String> {
        let failed = self.state.files.iter().filter(|(_, seen)| seen.failed);
        failed.map(|(name, _)| name.clone()).collect()
    }

    /// Return the scans that could not be read once more.
    pub fn retry_failed(&mut self) -> Result<(), CoreError> {
        self.state.files.retain(|_, seen| !seen.failed);
        self.save()
    }

    fn save(&self) -> Result<(), CoreError> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.state_file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Never leave half a file behind, it would make old scans look new or lost.
            let temp = self.state_file.with_extension("tmp");
            std::fs::write(&temp, serde_json::to_vec(&self.state)?)?;
            std::fs::rename(&temp, &self.state_file)
        };
        write().map_err(|e| {
            let file = self.state_file.display();
            CoreError::Processing(format!("failed writing {file}: {e}"))
        })
    }
}

fn list_scans(folder: &Path) -> Result<Vec<(String, Stamp)>, CoreError> {
    let problem = |e| CoreError::NotFound(format!("folder {}: {e}", folder.display()));
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(problem)? {
        let entry = entry.map_err(problem)?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // Files like ".scan.png" and "~scan.png" are only there while a program writes.
        if name.starts_with(['.', '~']) || !is_supported_extension(Path::new(&name)) {
            continue;
        }
        // Not from the directory entry, as Windows updates that one late.
        let Ok(meta) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if meta.is_file() {
            let modified = meta.modified().ok();
            let age = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let stamp = Stamp {
                size: meta.len(),
                modified_ms: age.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0)),
            };
            files.push((name, stamp));
        }
    }
    Ok(files)
}

/// False while another program still writes to the file.
fn is_complete(path: &Path) -> bool {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_AND_DELETE: u32 = 1 | 4;
        options.share_mode(SHARE_READ_AND_DELETE);
    }
    options.open(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("ocrcraft_watch_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("scans");
        assert!(std::fs::create_dir_all(&folder).is_ok());
        (folder, dir.join("state").join("watch.json"))
    }

    fn names(ready: Vec<PathBuf>) -> Vec<String> {
        let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned());
        ready.iter().filter_map(name).collect()
    }

    fn write(path: PathBuf, content: &str) {
        assert!(std::fs::write(path, content).is_ok());
    }

    #[test]
    fn only_new_complete_scans_are_returned() -> Result<(), CoreError> {
        let (folder, state) = scratch("new");
        write(folder.join("old.png"), "old");
        let mut watch = FolderWatch::start(&folder, &state);
        assert!(watch.poll()?.is_empty());

        write(folder.join("a.png"), "half");
        write(folder.join("empty.png"), "");
        write(folder.join("notes.txt"), "no scan");
        write(folder.join("~a.png"), "temporary");
        assert!(std::fs::create_dir_all(folder.join("sub.png")).is_ok());
        assert!(watch.poll()?.is_empty(), "seen for the first time");
        write(folder.join("a.png"), "half and the rest");
        assert!(watch.poll()?.is_empty(), "still growing");
        assert_eq!(names(watch.poll()?), ["a.png"]);
        assert_eq!(names(watch.poll()?), ["a.png"], "until it is marked");
        watch.mark(&folder.join("a.png"), false)?;
        assert!(watch.poll()?.is_empty());

        write(folder.join("a.png"), "another scan with the same name");
        assert!(watch.poll()?.is_empty());
        assert_eq!(names(watch.poll()?), ["a.png"]);
        Ok(())
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_scan_that_is_still_open_for_writing_waits() -> Result<(), CoreError> {
        let (folder, state) = scratch("open");
        let mut watch = FolderWatch::start(&folder, &state);
        watch.poll()?;
        write(folder.join("a.png"), "a");
        let writer = std::fs::OpenOptions::new()
            .append(true)
            .open(folder.join("a.png"));
        assert!(writer.is_ok());
        for _ in 0..3 {
            assert!(watch.poll()?.is_empty());
        }
        drop(writer);
        assert_eq!(names(watch.poll()?), ["a.png"]);
        Ok(())
    }

    #[test]
    fn scans_that_arrive_while_closed_are_found_later() -> Result<(), CoreError> {
        let (folder, state) = scratch("closed");
        write(folder.join("old.png"), "old");
        FolderWatch::start(&folder, &state).poll()?;
        write(folder.join("new.png"), "new");

        let mut watch = FolderWatch::resume(&folder, &state);
        watch.poll()?;
        assert_eq!(names(watch.poll()?), ["new.png"]);

        // Switched on again by hand, everything that is there counts as old.
        let mut watch = FolderWatch::start(&folder, &state);
        for _ in 0..3 {
            assert!(watch.poll()?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn a_missing_folder_loses_nothing() -> Result<(), CoreError> {
        let (folder, state) = scratch("missing");
        write(folder.join("old.png"), "old");
        let mut watch = FolderWatch::start(&folder, &state);
        watch.poll()?;
        let away = folder.with_file_name("away");
        assert!(std::fs::rename(&folder, &away).is_ok());
        assert!(watch.poll().is_err());

        // A network drive can also look empty for a while.
        assert!(std::fs::create_dir_all(&folder).is_ok());
        assert!(watch.poll()?.is_empty());
        assert!(std::fs::remove_dir_all(&folder).is_ok());
        assert!(std::fs::rename(&away, &folder).is_ok());
        for _ in 0..3 {
            assert!(watch.poll()?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn failed_scans_are_kept_and_can_be_tried_again() -> Result<(), CoreError> {
        let (folder, state) = scratch("failed");
        let mut watch = FolderWatch::start(&folder, &state);
        watch.poll()?;
        write(folder.join("bad.png"), "bad");
        watch.poll()?;
        watch.poll()?;
        watch.mark(&folder.join("bad.png"), true)?;

        let mut watch = FolderWatch::resume(&folder, &state);
        assert_eq!(watch.failed(), ["bad.png"]);
        assert!(watch.poll()?.is_empty());
        watch.retry_failed()?;
        assert!(watch.failed().is_empty());
        watch.poll()?;
        assert_eq!(names(watch.poll()?), ["bad.png"]);
        Ok(())
    }
}
