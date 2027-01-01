//! The folders an agent may use (`--automation-read-root`, `--automation-write-root`).
//!
//! [`Roots::guard`] looks at a command before it runs: every path in it is resolved (links,
//! junctions, relative paths) and must lie inside a folder the person gave. The command then
//! gets the resolved paths, so it opens what was checked.
//!
//! Not covered, and said so in `HELP.md`: a folder swapped between the check and the opening,
//! and OCRCraft's own data (the Corpus Depot, temporary pages).

use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

use crate::{Command, CoreError};

/// The folders one agent may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
}

fn refused(why: String) -> CoreError {
    CoreError::InvalidParameter(why)
}

fn folder(flag: &str, dir: &Path) -> Result<PathBuf, CoreError> {
    let wrong = |why: &str| refused(format!("{flag} {}: {why}", dir.display()));
    let real = dir.canonicalize().map_err(|e| wrong(&e.to_string()))?;
    if !real.is_dir() {
        return Err(wrong("this is not a folder"));
    }
    if real.to_string_lossy().starts_with(r"\\?\UNC") {
        return Err(wrong("folders on the network are not supported"));
    }
    Ok(real)
}

impl Roots {
    /// Both kinds are needed, and every folder must be there.
    pub fn new(read: &[PathBuf], write: &[PathBuf]) -> Result<Self, CoreError> {
        let all = |flag: &str, dirs: &[PathBuf]| -> Result<Vec<PathBuf>, CoreError> {
            if dirs.is_empty() {
                return Err(refused(format!(
                    "an agent needs to be told which folders it may use: {flag} DIR is missing (both --automation-read-root and --automation-write-root are required)"
                )));
            }
            dirs.iter().map(|d| folder(flag, d)).collect()
        };
        Ok(Self {
            read: all("--automation-read-root", read)?,
            write: all("--automation-write-root", write)?,
        })
    }

    /// Where results go that have a fixed folder when a person works.
    pub(crate) fn own_folder(&self, name: &str) -> Result<String, CoreError> {
        self.may_write(name)
    }

    /// Location of the isolated Corpus Depot database inside this agent's write folder.
    pub fn corpus_db_path(&self) -> Result<PathBuf, CoreError> {
        let dir = self.own_folder("corpus")?;
        Ok(PathBuf::from(dir).join("corpus.db"))
    }

    pub(crate) fn may_read(&self, given: &str) -> Result<String, CoreError> {
        self.allowed(given, false)
    }

    pub(crate) fn may_write(&self, given: &str) -> Result<String, CoreError> {
        self.allowed(given, true)
    }

    /// For commands that save their result beside the picture.
    fn may_write_beside(&self, given: &str) -> Result<String, CoreError> {
        let real = self.may_read(given)?;
        if let Some(folder) = Path::new(&real).parent() {
            self.may_write(&folder.to_string_lossy())?;
        }
        Ok(real)
    }

    /// Check a command and put the resolved paths into it. There is no catch-all arm on
    /// purpose: whoever adds a command has to say which files it touches.
    pub(crate) fn guard(&self, mut command: Command) -> Result<Command, CoreError> {
        let read = |path: &mut String| -> Result<(), CoreError> {
            *path = self.may_read(path)?;
            Ok(())
        };
        let write = |path: &mut String| -> Result<(), CoreError> {
            *path = self.may_write(path)?;
            Ok(())
        };
        let beside = |path: &mut String| -> Result<(), CoreError> {
            *path = self.may_write_beside(path)?;
            Ok(())
        };
        let named = |path: &Option<String>| path.as_deref().is_some_and(|p| !p.trim().is_empty());
        match &mut command {
            Command::SystemStatus
            | Command::EngineList
            | Command::OcrLanguages
            | Command::DiffCompare { .. }
            | Command::CorpusSearch { .. }
            | Command::CorpusList
            | Command::ScanList
            | Command::FilmList { .. }
            | Command::OrganizeClassify { .. }
            | Command::WikiCraftSearch { .. }
            // The scans of a photocopy go into a folder of the agent, see `dispatch`.
            | Command::ScanPhotocopy { .. } => {}
            Command::ScanEsclCapabilities { base_url } => {
                may_reach_escl(base_url)?;
            }
            Command::OcrProcess { path, .. }
            | Command::ImageCheckBlank { path, .. }
            | Command::PdfInspect { path }
            | Command::PhotoCraftSend { path, .. }
            | Command::LightCraftSend { path, .. }
            | Command::CorpusRegister {
                source_path: path, ..
            } => read(path)?,
            Command::ScanCapture { output_dir, .. } => {
                *output_dir = Some(match output_dir.as_deref() {
                    Some(dir) if !dir.trim().is_empty() => self.may_write(dir)?,
                    _ => self.own_folder("scans")?,
                });
            }
            Command::ScanEsclCapture {
                base_url,
                output_dir,
                ..
            } => {
                may_reach_escl(base_url)?;
                *output_dir = Some(match output_dir.as_deref() {
                    Some(dir) if !dir.trim().is_empty() => self.may_write(dir)?,
                    _ => self.own_folder("scans")?,
                });
            }
            Command::ScanInterleaveDuplex {
                odd_paths,
                even_paths,
                ..
            } => odd_paths.iter_mut().chain(even_paths).try_for_each(read)?,
            Command::ImageRotate { path, .. }
            | Command::ImageDeskew { path, .. }
            | Command::ImageSplitSpread { path, .. }
            | Command::ImageCleanShadow { path, .. }
            | Command::PhotoInvertNegative { path, .. }
            | Command::PhotoSplitBed { path, .. }
            | Command::PhotoDespeckle { path, .. }
            | Command::PhotoRestoreFading { path, .. }
            | Command::PhotoReduceGrain { path, .. } => beside(path)?,
            Command::PhotoIrClean { path, ir_path, .. } => {
                beside(path)?;
                if let Some(ir) = ir_path.as_mut().filter(|p| !p.trim().is_empty()) {
                    read(ir)?;
                }
            }
            Command::PdfCreateSearchable {
                image_path,
                output_path,
                ..
            } => {
                read(image_path)?;
                write(output_path)?;
            }
            Command::PdfCreateSearchableBatch {
                image_paths,
                output_path,
                ..
            } => {
                image_paths.iter_mut().try_for_each(read)?;
                write(output_path)?;
            }
            Command::PdfTransform {
                path, output_path, ..
            }
            | Command::PdfRedact {
                path, output_path, ..
            } => {
                read(path)?;
                write(output_path)?;
            }
            Command::ExportDocx { output_path, .. }
            | Command::ExportRtf { output_path, .. }
            | Command::ExportXlsx { output_path, .. }
            | Command::ExportEpub { output_path, .. } => write(output_path)?,
            Command::OrganizeFile {
                source_path,
                archive_root,
                ..
            } => {
                if let Some(path) = source_path.as_mut().filter(|p| !p.trim().is_empty()) {
                    read(path)?;
                }
                *archive_root = Some(match archive_root.as_deref() {
                    Some(dir) if !dir.trim().is_empty() => self.may_write(dir)?,
                    _ => self.own_folder("archive")?,
                });
            }
            Command::WikiCraftPublish { source_path, .. } => {
                if let Some(path) = source_path.as_mut().filter(|p| !p.trim().is_empty()) {
                    read(path)?;
                }
            }
            Command::BatchProcessFolder {
                inbox_dir,
                output_dir,
                move_processed,
                ..
            } => {
                if *move_processed {
                    write(inbox_dir)?;
                } else {
                    read(inbox_dir)?;
                }
                if !named(output_dir) {
                    let inside = Path::new(inbox_dir.as_str()).join("processed");
                    *output_dir = Some(inside.to_string_lossy().into_owned());
                }
                if let Some(dir) = output_dir {
                    write(dir)?;
                }
            }
            Command::ShoeboxProcess {
                input_paths,
                output_dir,
                ..
            } => {
                input_paths.iter_mut().try_for_each(read)?;
                write(output_dir)?;
            }
        }
        Ok(command)
    }

    fn allowed(&self, given: &str, writes: bool) -> Result<String, CoreError> {
        let given = given.trim();
        let refuse = |why: &str| {
            let list = |v: &[PathBuf]| v.iter().map(|p| shown(p)).collect::<Vec<_>>().join(", ");
            refused(format!(
                "not allowed to {} {given}: {why} (read folders: {}; write folders: {})",
                if writes { "write" } else { "read" },
                list(&self.read),
                list(&self.write)
            ))
        };
        if given.is_empty() {
            return Err(refuse("the path is empty"));
        }
        if let Some(why) = never_a_file(given) {
            return Err(refuse(why));
        }
        // A relative path belongs to the first write folder. `join` keeps an absolute one.
        let full = match self.write.first() {
            Some(home) => PathBuf::from(shown(home)).join(given),
            None => PathBuf::from(given),
        };
        let real = resolve(&full).ok_or_else(|| refuse("the path cannot be resolved"))?;
        let within = |dirs: &[PathBuf]| dirs.iter().any(|d| real.starts_with(d));
        if !(within(&self.write) || !writes && within(&self.read)) {
            return Err(refuse("it is outside the folders this agent was given"));
        }
        if real.is_file() && has_other_names(&real) {
            return Err(refuse(
                "it is a hard link: the same file has a second name, which may be outside; use a copy",
            ));
        }
        Ok(shown(&real))
    }
}

/// Hard links. A file is refused as well if Windows does not say how many names it has.
#[cfg(windows)]
fn has_other_names(file: &Path) -> bool {
    winapi_util::Handle::from_path(file)
        .and_then(winapi_util::file::information)
        .map_or(true, |info| info.number_of_links() != 1)
}

#[cfg(unix)]
fn has_other_names(file: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    file.metadata().map_or(true, |m| m.nlink() != 1)
}

/// A resolved path as people and programs write it, without Windows' `\\?\` in front.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.to_owned(),
        _ => text,
    }
}

/// Paths that must not even be looked at: network shares, devices, hidden streams.
fn never_a_file(path: &str) -> Option<&'static str> {
    let slashed = path.replace('\\', "/");
    if slashed.starts_with("//") || slashed.starts_with("/??/") {
        return Some("it is a network or device path");
    }
    let bytes = slashed.as_bytes();
    let has_drive = bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if cfg!(windows) && has_drive && bytes.get(2) != Some(&b'/') {
        return Some("it depends on the current folder of a drive");
    }
    let after_drive = if has_drive { &slashed[2..] } else { &slashed };
    if cfg!(windows) && after_drive.contains(':') {
        return Some("it names a hidden stream");
    }
    const DEVICES: [&str; 7] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"];
    for part in after_drive.split('/') {
        let stem = part.split('.').next().unwrap_or_default();
        let stem = stem.trim().to_uppercase();
        let port = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                n.chars().count() == 1
                    && n.chars().all(|c| "123456789\u{b9}\u{b2}\u{b3}".contains(c))
            });
        if port || DEVICES.contains(&stem.as_str()) {
            return Some("it is a device name");
        }
    }
    None
}

/// Restrict agent eSCL requests to local LAN, loopback, or `.local` mDNS scanners.
fn may_reach_escl(base_url: &str) -> Result<(), CoreError> {
    let trimmed = base_url.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .ok_or_else(|| {
            refused(format!(
                "not allowed to reach {trimmed}: eSCL URL must start with http:// or https://"
            ))
        })?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err(refused(format!(
            "not allowed to reach {trimmed}: eSCL URL must name a local scanner host without credentials"
        )));
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let end = after_open.find(']').ok_or_else(|| {
            refused(format!(
                "not allowed to reach {trimmed}: malformed IPv6 host"
            ))
        })?;
        &after_open[..end]
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || (host_lower.ends_with(".local")
            && host_lower.len() > ".local".len()
            && !host_lower.starts_with('.'))
    {
        return Ok(());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let allowed = match ip {
            IpAddr::V4(v4) => {
                let [a, b, _, _] = v4.octets();
                v4.is_loopback()
                    || a == 10
                    || (a == 172 && (16..=31).contains(&b))
                    || (a == 192 && b == 168)
            }
            IpAddr::V6(v6) => {
                let first = v6.segments()[0];
                v6.is_loopback() || (first & 0xfe00) == 0xfc00
            }
        };
        if allowed {
            return Ok(());
        }
    }
    Err(refused(format!(
        "not allowed to reach {trimmed}: agents may only contact local LAN, loopback, or .local eSCL scanners"
    )))
}

/// The real place of a path. What is not there yet is judged by its nearest folder that is.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut here = path;
    loop {
        match here.canonicalize() {
            Ok(real) => return Some(rest.iter().rev().fold(real, |p, part| p.join(part))),
            // A link to nowhere: writing to it would create its target.
            Err(_) if here.symlink_metadata().is_ok() => return None,
            Err(_) => {
                match here.components().next_back()? {
                    Component::Normal(name) => rest.push(name.to_owned()),
                    _ => return None, // `..` below something that is not there
                }
                here = here.parent()?;
            }
        }
    }
}
