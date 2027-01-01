//! Plustek OpticFilm scanner discovery & status (Slice 1 of `docs/OPTICFILM_PLAN.md`).
//!
//! Pure-Rust, zero-unsafe probe for Plustek driver presence and OpticFilm USB device IDs
//! (`07b3:130d` older 8200i vs `07b3:1825` newer 8200i / 8300i), plus a deterministic mock
//! scanner mode for automated testing without physical hardware.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilmScannerDevice {
    pub id: String,
    pub model: String,
    pub usb_vid_pid: String,
    pub variant: String,
    pub supports_infrared: bool,
    pub max_dpi: u32,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilmScannerInventory {
    pub driver_installed: bool,
    pub driver_paths: Vec<String>,
    pub usbscan_present: bool,
    pub helper_installed: bool,
    pub scanners: Vec<FilmScannerDevice>,
    pub notes: Vec<String>,
}

fn find_plustek_driver_paths() -> Vec<String> {
    let mut found = Vec::new();
    #[cfg(target_os = "windows")]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(env_key) {
                candidates.push(PathBuf::from(&base).join("Plustek"));
            }
        }
        if let Ok(sys) = std::env::var("SystemRoot") {
            candidates.push(PathBuf::from(&sys).join("twain_32").join("Plustek"));
        }
        for path in candidates {
            if path.exists() {
                found.push(path.to_string_lossy().into_owned());
            }
        }
    }
    found
}

fn has_usbscan_driver() -> bool {
    #[cfg(target_os = "windows")]
    {
        std::env::var("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("drivers")
            .join("usbscan.sys")
            .is_file()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

fn has_film_helper_exe() -> bool {
    let exe_name = if cfg!(windows) {
        "ocrcraft-film.exe"
    } else {
        "ocrcraft-film"
    };
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            if dir.join(exe_name).is_file() {
                return true;
            }
        }
    }
    false
}

/// Inspect Plustek OpticFilm driver & helper readiness. When `include_mock` is true,
/// appends a deterministic virtual OpticFilm 8200i (07b3:1825) for offline testing.
pub fn list_film_scanners(include_mock: bool) -> FilmScannerInventory {
    let driver_paths = find_plustek_driver_paths();
    let driver_installed = !driver_paths.is_empty();
    let usbscan_present = has_usbscan_driver();
    let helper_installed = has_film_helper_exe();

    let mut scanners = Vec::new();
    let mut notes = Vec::new();

    if include_mock {
        scanners.push(FilmScannerDevice {
            id: "mock:opticfilm-8200i".to_string(),
            model: "Plustek OpticFilm 8200i (Mock)".to_string(),
            usb_vid_pid: "07b3:1825".to_string(),
            variant: "newer-8200i-1825".to_string(),
            supports_infrared: true,
            max_dpi: 3600,
            connected: true,
        });
        notes.push("Mock OpticFilm 8200i included for hardware-free testing.".to_string());
    }

    if !driver_installed {
        notes.push(
            "Plustek driver folder not found in Program Files or twain_32; install Plustek driver or scan via vendor software and open files in Photo Scan."
                .to_string(),
        );
    }
    if !helper_installed {
        notes.push(
            "Direct capture helper (ocrcraft-film) is not built yet (Slice 2+ of docs/OPTICFILM_PLAN.md)."
                .to_string(),
        );
    }

    FilmScannerInventory {
        driver_installed,
        driver_paths,
        usbscan_present,
        helper_installed,
        scanners,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_film_scanners_mock_returns_8200i_with_infrared() {
        let inv = list_film_scanners(true);
        assert_eq!(inv.scanners.len(), 1);
        assert_eq!(inv.scanners[0].usb_vid_pid, "07b3:1825");
        assert!(inv.scanners[0].supports_infrared);
        assert_eq!(inv.scanners[0].max_dpi, 3600);
    }

    #[test]
    fn list_film_scanners_without_mock_reports_honest_status() {
        let inv = list_film_scanners(false);
        assert!(inv.scanners.is_empty());
        assert!(!inv.notes.is_empty());
    }
}
