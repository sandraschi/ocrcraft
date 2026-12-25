use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
#[cfg(any(target_os = "windows", test))]
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// One look at a running scan job.
#[cfg(any(target_os = "windows", test))]
enum ScanPoll<T> {
    NotStarted,
    Running,
    Finished(T),
}

/// Wait for a scan job. Windows can hand the job over before it has started, so
/// `NotStarted` means "ask again" until `start_limit`, not failure.
#[cfg(any(target_os = "windows", test))]
fn wait_for_scan<T>(
    mut poll: impl FnMut() -> Result<ScanPoll<T>, String>,
    start_limit: Duration,
    total_limit: Duration,
    interval: Duration,
) -> Result<T, String> {
    let begun = Instant::now();
    loop {
        let waited = begun.elapsed();
        match poll()? {
            ScanPoll::Finished(value) => return Ok(value),
            ScanPoll::NotStarted if waited >= start_limit => {
                return Err(format!(
                    "scan did not start within {} s",
                    start_limit.as_secs()
                ));
            }
            _ if waited >= total_limit => {
                return Err(format!(
                    "scan did not finish within {} s",
                    total_limit.as_secs()
                ));
            }
            _ => std::thread::sleep(interval),
        }
    }
}

fn snapshot_dir_files(dir: &Path) -> HashMap<PathBuf, Option<SystemTime>> {
    let mut map = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let mtime = entry.metadata().ok().and_then(|m| m.modified().ok());
                map.insert(p, mtime);
            }
        }
    }
    map
}

fn detect_new_scan_files(dir: &Path, before: &HashMap<PathBuf, Option<SystemTime>>) -> Vec<String> {
    let mut found: Vec<(Option<SystemTime>, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let is_img = p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "bmp" | "png" | "jpg" | "jpeg" | "tif" | "tiff" | "pdf"
                )
            });
            if !is_img {
                continue;
            }
            let mtime = entry.metadata().ok().and_then(|m| m.modified().ok());
            let is_new = match before.get(&p) {
                None => true,
                Some(prev) => mtime != *prev,
            };
            if is_new {
                found.push((mtime, p));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    found
        .into_iter()
        .map(|(_, p)| p.to_string_lossy().into_owned())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScannerProtocol {
    Wia,
    Twain,
    Escl,
    Sane,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannerDevice {
    pub id: String,
    pub name: String,
    pub protocol: ScannerProtocol,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannerInventory {
    pub devices: Vec<ScannerDevice>,
    pub supported_protocols: Vec<ScannerProtocol>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanCaptureReport {
    pub device_id: String,
    pub source: String,
    pub mode: String,
    pub duplex: bool,
    pub duplex_supported: Option<bool>,
    pub requested_dpi: Option<u32>,
    pub actual_dpi: Option<u32>,
    pub output_dir: String,
    pub files: Vec<String>,
    pub warnings: Vec<String>,
}

/// Interleave odd and even page paths from a manual duplex scan on a simplex feeder.
/// When `reverse_even` is true (standard face-up stack flip), `even_paths` is reversed
/// so `[p1, p3, p5]` + `[p6, p4, p2]` becomes `[p1, p2, p3, p4, p5, p6]`.
pub fn interleave_duplex_pages(
    odd_paths: &[String],
    even_paths: &[String],
    reverse_even: bool,
) -> Result<Vec<String>, CoreError> {
    if odd_paths.is_empty() && even_paths.is_empty() {
        return Err(CoreError::InvalidParameter(
            "odd_paths and even_paths cannot both be empty".to_string(),
        ));
    }
    let mut evens: Vec<String> = even_paths.to_vec();
    if reverse_even {
        evens.reverse();
    }
    let max_len = odd_paths.len().max(evens.len());
    let mut out = Vec::with_capacity(odd_paths.len() + evens.len());
    for i in 0..max_len {
        if let Some(o) = odd_paths.get(i) {
            out.push(o.clone());
        }
        if let Some(e) = evens.get(i) {
            out.push(e.clone());
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotocopyReport {
    pub files: Vec<String>,
    /// Number of print jobs handed off to the OS print spooler (does not confirm physical paper output).
    pub jobs_started: usize,
    pub warnings: Vec<String>,
}

/// Run a console helper without a window of its own flashing up over the app.
pub(crate) fn hide_console(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(target_os = "windows")]
fn build_windows_print_command(path: &str, dry_run: bool) -> std::process::Command {
    let script = if dry_run {
        "$p = $env:OCRCRAFT_PRINT_PATH; if (-not (Test-Path -LiteralPath $p -PathType Leaf)) { exit 2 }; [Console]::Out.Write($p)"
    } else {
        "$p = $env:OCRCRAFT_PRINT_PATH; if (-not (Test-Path -LiteralPath $p -PathType Leaf)) { exit 2 }; Start-Process -FilePath $p -Verb Print"
    };
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("OCRCRAFT_PRINT_PATH", path);
    hide_console(&mut cmd);
    cmd
}

pub fn print_image_file(path: &str) -> Result<(), CoreError> {
    let trimmed = path.trim();
    let p = Path::new(trimmed);
    if !p.is_file() {
        return Err(CoreError::NotFound(format!(
            "file not found for printing: {path}"
        )));
    }
    #[cfg(target_os = "windows")]
    {
        let status = build_windows_print_command(trimmed, false)
            .status()
            .map_err(|e| CoreError::Processing(format!("failed launching print verb: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(CoreError::Processing(format!(
                "system print exited with status {status}"
            )))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let status = std::process::Command::new("lp")
            .arg("--")
            .arg(trimmed)
            .status()
            .map_err(|e| CoreError::Processing(format!("lp print failed: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(CoreError::Processing(format!(
                "lp exited with status {status}"
            )))
        }
    }
}

/// 1-click Photocopy: scan from the connected scanner and send every captured page
/// directly to the default system printer.
pub fn photocopy_scan(
    device_id: Option<&str>,
    source: &str,
    mode: &str,
    dpi: Option<u32>,
    duplex: bool,
) -> Result<PhotocopyReport, CoreError> {
    let cap = capture_scan(device_id, source, None, mode, dpi, duplex)?;
    let mut warnings = cap.warnings;
    let mut jobs_started = 0usize;
    for file in &cap.files {
        match print_image_file(file) {
            Ok(()) => jobs_started += 1,
            Err(err) => warnings.push(format!("print failed for {file}: {err}")),
        }
    }
    Ok(PhotocopyReport {
        files: cap.files,
        jobs_started,
        warnings,
    })
}

#[cfg(target_os = "windows")]
pub fn capture_scan(
    device_id: Option<&str>,
    source: &str,
    output_dir: Option<&str>,
    mode: &str,
    dpi: Option<u32>,
    duplex: bool,
) -> Result<ScanCaptureReport, CoreError> {
    use std::path::PathBuf;

    use windows::core::HSTRING;
    use windows::Devices::Scanners::{ImageScanner, ImageScannerScanSource};
    use windows::Foundation::AsyncStatus;
    use windows::Storage::StorageFolder;

    const E_ASYNC_OPERATION_NOT_STARTED: windows::core::HRESULT =
        windows::core::HRESULT(0x8000_0019_u32 as i32);

    let chosen_id = match device_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => id.to_string(),
        None => {
            let inv = list_scanners()?;
            inv.devices
                .into_iter()
                .find(|d| d.enabled)
                .map(|d| d.id)
                .ok_or_else(|| {
                    CoreError::NotFound(
                        "no enabled scanner detected via Windows ImageScanner".to_string(),
                    )
                })?
        }
    };

    let dest_dir = match output_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            if d.contains("..") {
                return Err(CoreError::InvalidParameter(
                    "output_dir must not contain '..'".to_string(),
                ));
            }
            PathBuf::from(d)
        }
        None => {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            base.join("ocrcraft").join("scans")
        }
    };
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| CoreError::Processing(format!("failed to create scan folder: {e}")))?;

    let abs_dir = dest_dir
        .canonicalize()
        .map_err(|e| CoreError::Processing(format!("cannot resolve scan folder: {e}")))?;
    let clean_dir = abs_dir
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .map(String::from)
        .unwrap_or_else(|| abs_dir.to_string_lossy().into_owned());

    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(&clean_dir))
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("WinRT StorageFolder open failed: {e}")))?;

    let scanner = ImageScanner::FromIdAsync(&HSTRING::from(&chosen_id))
        .and_then(|op| op.get())
        .map_err(|e| {
            CoreError::Processing(format!("WinRT ImageScanner::FromIdAsync failed: {e}"))
        })?;

    let mut warnings = Vec::new();
    let src_low = source.to_lowercase();
    if matches!(src_low.as_str(), "transparency" | "film" | "slide") {
        warnings.push(
            "WinRT ImageScanner uses the flatbed source and does not control a transparency/film backlight; dedicated film backlight requires a TWAIN/vendor driver".to_string(),
        );
    }

    let scan_source = match src_low.as_str() {
        "flatbed" | "transparency" | "film" | "slide" => ImageScannerScanSource::Flatbed,
        "feeder" | "adf" => ImageScannerScanSource::Feeder,
        "auto" => ImageScannerScanSource::AutoConfigured,
        _ => ImageScannerScanSource::Default,
    };

    let target_dpi = dpi.or(match mode.to_lowercase().as_str() {
        "photo" => Some(600),
        "slide" | "negative_color" | "negative_bw" => Some(2400),
        _ => None,
    });
    let mut actual_dpi: Option<u32> = None;
    let mut duplex_supported: Option<bool> = None;

    let use_feeder = matches!(scan_source, ImageScannerScanSource::Feeder) || duplex;
    if use_feeder {
        match scanner.FeederConfiguration() {
            Ok(cfg) => {
                if let Ok(can_dup) = cfg.CanScanDuplex() {
                    duplex_supported = Some(can_dup);
                    if duplex {
                        if can_dup {
                            if let Err(err) = cfg.SetDuplex(true) {
                                warnings.push(format!("SetDuplex(true) rejected: {err}"));
                            }
                        } else {
                            warnings.push(
                                "Scanner feeder does not support hardware duplex; use manual duplex interleave instead".to_string(),
                            );
                        }
                    } else {
                        let _ = cfg.SetDuplex(false);
                    }
                }
                if let Some(d) = target_dpi {
                    let res = windows::Devices::Scanners::ImageScannerResolution {
                        DpiX: d as f32,
                        DpiY: d as f32,
                    };
                    if let Err(err) = cfg.SetDesiredResolution(res) {
                        warnings.push(format!(
                            "Feeder SetDesiredResolution({d} DPI) rejected: {err}"
                        ));
                    }
                }
                if let Ok(actual) = cfg.ActualResolution() {
                    if actual.DpiX > 0.0 {
                        actual_dpi = Some(actual.DpiX.round() as u32);
                    }
                }
                let mode_low = mode.to_lowercase();
                if matches!(mode_low.as_str(), "photo" | "slide" | "negative_color") {
                    if let Err(err) =
                        cfg.SetColorMode(windows::Devices::Scanners::ImageScannerColorMode::Color)
                    {
                        warnings.push(format!("Feeder SetColorMode(Color) rejected: {err}"));
                    }
                } else if mode_low == "negative_bw" {
                    if let Err(err) = cfg
                        .SetColorMode(windows::Devices::Scanners::ImageScannerColorMode::Grayscale)
                    {
                        warnings.push(format!("Feeder SetColorMode(Grayscale) rejected: {err}"));
                    }
                }
            }
            Err(err) => {
                warnings.push(format!(
                    "FeederConfiguration unavailable on this scanner: {err}"
                ));
            }
        }
    } else {
        match scanner.FlatbedConfiguration() {
            Ok(cfg) => {
                if let Some(d) = target_dpi {
                    let res = windows::Devices::Scanners::ImageScannerResolution {
                        DpiX: d as f32,
                        DpiY: d as f32,
                    };
                    if let Err(err) = cfg.SetDesiredResolution(res) {
                        warnings.push(format!("SetDesiredResolution({d} DPI) rejected: {err}"));
                    }
                }
                if let Ok(actual) = cfg.ActualResolution() {
                    if actual.DpiX > 0.0 {
                        actual_dpi = Some(actual.DpiX.round() as u32);
                    }
                }
                let mode_low = mode.to_lowercase();
                if matches!(mode_low.as_str(), "photo" | "slide" | "negative_color") {
                    if let Err(err) =
                        cfg.SetColorMode(windows::Devices::Scanners::ImageScannerColorMode::Color)
                    {
                        warnings.push(format!("SetColorMode(Color) rejected: {err}"));
                    }
                } else if mode_low == "negative_bw" {
                    if let Err(err) = cfg
                        .SetColorMode(windows::Devices::Scanners::ImageScannerColorMode::Grayscale)
                    {
                        warnings.push(format!("SetColorMode(Grayscale) rejected: {err}"));
                    }
                }
            }
            Err(err) => {
                if target_dpi.is_some() {
                    warnings.push(format!(
                        "FlatbedConfiguration unavailable; requested DPI/color mode could not be applied: {err}"
                    ));
                }
            }
        }
    }

    let before_files = snapshot_dir_files(&abs_dir);
    let scan_attempt = scanner
        .ScanFilesToFolderAsync(scan_source, &folder)
        .map_err(|e| e.to_string())
        .and_then(|op| {
            // Status() and GetResults() both report E_ASYNC_OPERATION_NOT_STARTED while
            // the driver is still preparing the job, so op.get() would give up too early.
            let res = wait_for_scan(
                || {
                    let state = op.Status().and_then(|status| {
                        if status == AsyncStatus::Started {
                            Ok(ScanPoll::Running)
                        } else {
                            op.GetResults().map(ScanPoll::Finished)
                        }
                    });
                    match state {
                        Err(e) if e.code() == E_ASYNC_OPERATION_NOT_STARTED => {
                            Ok(ScanPoll::NotStarted)
                        }
                        other => other.map_err(|e| e.to_string()),
                    }
                },
                Duration::from_secs(60),
                Duration::from_secs(30 * 60),
                Duration::from_millis(200),
            );
            if res.is_err() {
                // Best effort: stop a job we no longer wait for; the error is reported below.
                let _ = op.Cancel();
            }
            res
        });

    let mut raw_files: Vec<String> = Vec::new();
    match scan_attempt {
        Ok(scan_res) => {
            if let Ok(scanned) = scan_res.ScannedFiles() {
                let count = scanned.Size().unwrap_or(0);
                for i in 0..count {
                    if let Ok(f) = scanned.GetAt(i) {
                        if let Ok(p) = f.Path() {
                            let s = p.to_string_lossy();
                            if !s.is_empty() {
                                raw_files.push(s);
                            }
                        }
                    }
                }
            }
        }
        Err(err) => {
            // Some WIA drivers (e.g. Canon LiDE 400 HTTP) write the BMP file to disk
            // even when WinRT returns a trailing error; check the folder diff before failing.
            let diff_files = detect_new_scan_files(&abs_dir, &before_files);
            if diff_files.is_empty() {
                return Err(CoreError::Processing(format!(
                    "WinRT ScanFilesToFolderAsync failed: {err}"
                )));
            }
            warnings.push(format!(
                "WinRT returned trailing error after writing scan file(s): {err}"
            ));
            raw_files = diff_files;
        }
    }

    if raw_files.is_empty() {
        raw_files = detect_new_scan_files(&abs_dir, &before_files);
    }

    let mut files = Vec::new();
    for path_s in raw_files {
        let mode_low = mode.to_lowercase();
        if mode_low == "negative_color" {
            match crate::photo::invert_negative(&path_s, "c41", 1.0) {
                Ok(inv) => {
                    files.push(inv.output_path);
                    continue;
                }
                Err(err) => {
                    warnings.push(format!(
                        "C-41 negative inversion failed for {path_s} (returning raw scan): {err}"
                    ));
                }
            }
        } else if mode_low == "negative_bw" {
            match crate::photo::invert_negative(&path_s, "bw", 1.0) {
                Ok(inv) => {
                    files.push(inv.output_path);
                    continue;
                }
                Err(err) => {
                    warnings.push(format!(
                        "B&W negative inversion failed for {path_s} (returning raw scan): {err}"
                    ));
                }
            }
        }
        files.push(path_s);
    }

    Ok(ScanCaptureReport {
        device_id: chosen_id,
        source: source.to_string(),
        mode: mode.to_string(),
        duplex,
        duplex_supported,
        requested_dpi: target_dpi,
        actual_dpi,
        output_dir: clean_dir,
        files,
        warnings,
    })
}

#[cfg(not(target_os = "windows"))]
pub fn capture_scan(
    _device_id: Option<&str>,
    _source: &str,
    _output_dir: Option<&str>,
    _mode: &str,
    _dpi: Option<u32>,
    _duplex: bool,
) -> Result<ScanCaptureReport, CoreError> {
    Err(CoreError::NotImplemented(
        "scan.capture via ImageScanner is Windows-only; eSCL/SANE capture lands in a future release".to_string(),
    ))
}

#[cfg(target_os = "windows")]
pub fn list_scanners() -> Result<ScannerInventory, CoreError> {
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Devices::Scanners::ImageScanner;

    let mut devices = Vec::new();
    let selector = ImageScanner::GetDeviceSelector()
        .map_err(|e| CoreError::Processing(format!("ImageScanner selector failed: {e}")))?;
    let found = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("DeviceInformation enumeration failed: {e}")))?;

    let count = found.Size().unwrap_or(0);
    for i in 0..count {
        if let Ok(info) = found.GetAt(i) {
            let id = info.Id().map(|s| s.to_string_lossy()).unwrap_or_default();
            let name = info
                .Name()
                .map(|s| s.to_string_lossy())
                .unwrap_or_else(|_| "Unnamed Scanner".to_string());
            let enabled = info.IsEnabled().unwrap_or(true);
            devices.push(ScannerDevice {
                id,
                name,
                protocol: ScannerProtocol::Wia,
                enabled,
            });
        }
    }

    Ok(ScannerInventory {
        devices,
        supported_protocols: vec![
            ScannerProtocol::Wia,
            ScannerProtocol::Twain,
            ScannerProtocol::Escl,
        ],
        notes: "Windows ImageScanner (WIA/eSCL) enumerated live; native TWAIN DSM adapter planned in ocrcraft-twain."
            .to_string(),
    })
}

#[cfg(not(target_os = "windows"))]
pub fn list_scanners() -> Result<ScannerInventory, CoreError> {
    Ok(ScannerInventory {
        devices: Vec::new(),
        supported_protocols: vec![ScannerProtocol::Escl, ScannerProtocol::Sane],
        notes: "SANE and eSCL/AirScan discovery planned for Linux/macOS.".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(1);

    #[test]
    fn wait_for_scan_keeps_waiting_when_job_is_not_started_yet() {
        let mut polls = 0;
        let res = wait_for_scan(
            || {
                polls += 1;
                Ok(match polls {
                    1..=3 => ScanPoll::NotStarted,
                    4..=6 => ScanPoll::Running,
                    _ => ScanPoll::Finished("page.bmp"),
                })
            },
            Duration::from_secs(5),
            Duration::from_secs(5),
            TICK,
        );
        assert_eq!(res, Ok("page.bmp"));
        assert_eq!(polls, 7);
    }

    #[test]
    fn wait_for_scan_times_out_and_passes_real_errors_through() {
        let short = Duration::from_millis(20);
        let long = Duration::from_secs(5);
        let never_started: Result<(), String> =
            wait_for_scan(|| Ok(ScanPoll::NotStarted), short, long, TICK);
        assert!(never_started.is_err_and(|e| e.contains("did not start")));

        let never_done: Result<(), String> =
            wait_for_scan(|| Ok(ScanPoll::Running), long, short, TICK);
        assert!(never_done.is_err_and(|e| e.contains("did not finish")));

        let failed: Result<(), String> =
            wait_for_scan(|| Err("paper jam".to_string()), long, long, TICK);
        assert_eq!(failed, Err("paper jam".to_string()));
    }

    #[test]
    fn detect_new_scan_files_finds_added_bmp_scan() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_scandiff_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;
        let existing = dir.join("old.bmp");
        std::fs::write(&existing, b"old")
            .map_err(|e| CoreError::Processing(format!("write old: {e}")))?;

        let before = snapshot_dir_files(&dir);
        let added = dir.join("SCN_20261224.bmp");
        std::fs::write(&added, b"new-scan")
            .map_err(|e| CoreError::Processing(format!("write new: {e}")))?;

        let diff = detect_new_scan_files(&dir, &before);
        assert_eq!(diff.len(), 1);
        assert!(diff[0].ends_with("SCN_20261224.bmp"));

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn interleave_duplex_pages_reverses_even_stack() -> Result<(), CoreError> {
        let odd = vec![
            "p1.png".to_string(),
            "p3.png".to_string(),
            "p5.png".to_string(),
        ];
        let even = vec![
            "p6.png".to_string(),
            "p4.png".to_string(),
            "p2.png".to_string(),
        ];
        let merged = interleave_duplex_pages(&odd, &even, true)?;
        assert_eq!(
            merged,
            vec!["p1.png", "p2.png", "p3.png", "p4.png", "p5.png", "p6.png"]
        );
        Ok(())
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn print_command_preserves_special_chars_without_shell_injection() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!(
            "ocrcraft print test {} $var 'quoted'",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;
        let nasty = dir.join("scan ;Write-Output INJECTED;$env:USERNAME'file'.png");
        std::fs::write(&nasty, b"stub")
            .map_err(|e| CoreError::Processing(format!("write nasty: {e}")))?;

        let nasty_str = nasty.to_string_lossy().into_owned();
        let out = build_windows_print_command(&nasty_str, true)
            .output()
            .map_err(|e| CoreError::Processing(format!("run dry print: {e}")))?;
        let _ = std::fs::remove_dir_all(&dir);

        assert!(out.status.success(), "dry-run print script should succeed");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            stdout, nasty_str,
            "path with spaces, ';', '$', and single quotes must arrive verbatim without shell expansion"
        );
        assert!(
            !stdout.contains("INJECTED\r") && !stdout.contains("INJECTED\n"),
            "injected command must never execute"
        );
        Ok(())
    }
}
