use std::path::PathBuf;
use std::process::Command as ProcessCommand;

use chrono::Utc;

use crate::photo::{check_safe_input, PhotoCraftHandoffReport};
use crate::CoreError;

fn find_installed_craft_bin(env_var: &str, folder_name: &str, exe_stem: &str) -> Option<PathBuf> {
    if let Ok(env_bin) = std::env::var(env_var) {
        let p = PathBuf::from(env_bin.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) {
        format!("{exe_stem}.exe")
    } else {
        exe_stem.to_string()
    };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        for root_env in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(pf) = std::env::var(root_env) {
                let cand = PathBuf::from(pf).join(folder_name).join(&exe_name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let cand = PathBuf::from(local)
                .join("Programs")
                .join(folder_name)
                .join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = folder_name;
    None
}

fn find_photocraft_bin() -> Option<PathBuf> {
    find_installed_craft_bin("PHOTOCRAFT_BIN", "PhotoCraft", "photocraft")
}

/// Stage a scanned photo/slide and its capture metadata for StoryTold PhotoCraft,
/// launching `photocraft <image_path>` automatically if installed on PATH or `PHOTOCRAFT_BIN`.
pub fn send_to_photocraft(
    image_path: &str,
    label: Option<&str>,
    dpi: Option<u32>,
    film_mode: Option<&str>,
    handoff_override: Option<&str>,
) -> Result<PhotoCraftHandoffReport, CoreError> {
    let src = check_safe_input(image_path)?;
    let handoff_dir = match handoff_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("PHOTOCRAFT_HANDOFF_DIR")
                .ok()
                .map(PathBuf::from)
        }) {
        Some(p) => p,
        None => {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            base.join("ocrcraft").join("photocraft-handoff")
        }
    };
    std::fs::create_dir_all(&handoff_dir).map_err(|e| {
        CoreError::Processing(format!("failed creating photocraft handoff dir: {e}"))
    })?;

    let base_stem = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| src.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("scan");
    let clean_stem: String = base_stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png");

    let mut counter: u32 = 1;
    let (staged_img, meta_path) = loop {
        let stem_n = if counter == 1 {
            clean_stem.clone()
        } else {
            format!("{clean_stem}_{counter}")
        };
        let img_cand = handoff_dir.join(format!("{stem_n}.{ext}"));
        let meta_cand = handoff_dir.join(format!("{stem_n}.photocraft.json"));
        if !img_cand.exists() && !meta_cand.exists() {
            break (img_cand, meta_cand);
        }
        counter = counter.saturating_add(1);
    };

    std::fs::copy(&src, &staged_img)
        .map_err(|e| CoreError::Processing(format!("failed copying image to handoff: {e}")))?;

    let meta_json = serde_json::json!({
        "source_app": "ocrcraft",
        "source_path": src.to_string_lossy(),
        "staged_image_path": staged_img.to_string_lossy(),
        "dpi": dpi,
        "film_mode": film_mode,
        "staged_at": Utc::now().to_rfc3339(),
    });
    let meta_str = serde_json::to_string_pretty(&meta_json)
        .map_err(|e| CoreError::Processing(format!("failed serializing handoff metadata: {e}")))?;
    std::fs::write(&meta_path, meta_str)
        .map_err(|e| CoreError::Processing(format!("failed writing handoff metadata: {e}")))?;

    let mut delivered_via = "handoff-folder".to_string();
    if handoff_override.is_none() {
        if let Some(bin) = find_photocraft_bin() {
            if ProcessCommand::new(bin).arg(&staged_img).spawn().is_ok() {
                delivered_via = "photocraft-app".to_string();
            }
        }
    }

    Ok(PhotoCraftHandoffReport {
        source_path: src.to_string_lossy().into_owned(),
        staged_image_path: staged_img.to_string_lossy().into_owned(),
        metadata_path: meta_path.to_string_lossy().into_owned(),
        delivered_via,
        dpi,
        film_mode: film_mode.map(String::from),
    })
}

fn find_lightcraft_bin() -> Option<PathBuf> {
    find_installed_craft_bin("LIGHTCRAFT_BIN", "LightCraft", "lightcraft")
}

/// Stage a scanned photo or slide with metadata for StoryTold LightCraft,
/// launching `lightcraft <image_path>` when installed on PATH or `LIGHTCRAFT_BIN`.
pub fn send_to_lightcraft(
    image_path: &str,
    label: Option<&str>,
    dpi: Option<u32>,
    film_mode: Option<&str>,
    handoff_override: Option<&str>,
) -> Result<PhotoCraftHandoffReport, CoreError> {
    let src = check_safe_input(image_path)?;
    let handoff_dir = match handoff_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("LIGHTCRAFT_HANDOFF_DIR")
                .ok()
                .map(PathBuf::from)
        }) {
        Some(p) => p,
        None => {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            base.join("ocrcraft").join("lightcraft-handoff")
        }
    };
    std::fs::create_dir_all(&handoff_dir).map_err(|e| {
        CoreError::Processing(format!("failed creating lightcraft handoff dir: {e}"))
    })?;

    let base_stem = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| src.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("slide");
    let clean_stem: String = base_stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png");

    let mut counter: u32 = 1;
    let (staged_img, meta_path) = loop {
        let stem_n = if counter == 1 {
            clean_stem.clone()
        } else {
            format!("{clean_stem}_{counter}")
        };
        let img_cand = handoff_dir.join(format!("{stem_n}.{ext}"));
        let meta_cand = handoff_dir.join(format!("{stem_n}.lightcraft.json"));
        if !img_cand.exists() && !meta_cand.exists() {
            break (img_cand, meta_cand);
        }
        counter = counter.saturating_add(1);
    };

    std::fs::copy(&src, &staged_img).map_err(|e| {
        CoreError::Processing(format!("failed copying image to lightcraft handoff: {e}"))
    })?;

    let meta_json = serde_json::json!({
        "source_app": "ocrcraft",
        "target_app": "lightcraft",
        "source_path": src.to_string_lossy(),
        "staged_image_path": staged_img.to_string_lossy(),
        "dpi": dpi,
        "film_mode": film_mode,
        "staged_at": Utc::now().to_rfc3339(),
    });
    let meta_str = serde_json::to_string_pretty(&meta_json).map_err(|e| {
        CoreError::Processing(format!("failed serializing lightcraft metadata: {e}"))
    })?;
    std::fs::write(&meta_path, meta_str)
        .map_err(|e| CoreError::Processing(format!("failed writing lightcraft metadata: {e}")))?;

    let mut delivered_via = "handoff-folder".to_string();
    if handoff_override.is_none() {
        if let Some(bin) = find_lightcraft_bin() {
            if ProcessCommand::new(bin).arg(&staged_img).spawn().is_ok() {
                delivered_via = "lightcraft-app".to_string();
            }
        }
    }

    Ok(PhotoCraftHandoffReport {
        source_path: src.to_string_lossy().into_owned(),
        staged_image_path: staged_img.to_string_lossy().into_owned(),
        metadata_path: meta_path.to_string_lossy().into_owned(),
        delivered_via,
        dpi,
        film_mode: film_mode.map(String::from),
    })
}
