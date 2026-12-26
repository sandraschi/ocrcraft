use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use chrono::Utc;
use image::{GenericImageView, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

use crate::paths::plain_path;
use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoProcessReport {
    pub operation: String,
    pub source_path: String,
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BedPhotoCrop {
    pub index: usize,
    pub bbox: [u32; 4],
    pub width: u32,
    pub height: u32,
    pub output_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BedSplitReport {
    pub source_path: String,
    pub detected_background_rgb: [u8; 3],
    pub crops: Vec<BedPhotoCrop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoCraftHandoffReport {
    pub source_path: String,
    pub staged_image_path: String,
    pub metadata_path: String,
    pub delivered_via: String,
    pub dpi: Option<u32>,
    pub film_mode: Option<String>,
}

fn check_safe_input(raw: &str) -> Result<PathBuf, CoreError> {
    let trimmed = plain_path(raw, "path")?;
    let p = PathBuf::from(trimmed);
    if !p.is_file() {
        return Err(CoreError::NotFound(format!("image not found: {trimmed}")));
    }
    Ok(p)
}

/// The same for commands that open the picture and would only see its first page.
fn check_single_photo(raw: &str) -> Result<PathBuf, CoreError> {
    let path = check_safe_input(raw)?;
    crate::page_images::refuse_many_pages(&path)?;
    Ok(path)
}

fn allocate_unique_output(parent: &Path, stem: &str, suffix: &str, ext: &str) -> PathBuf {
    let mut counter: u32 = 1;
    loop {
        let fname = if counter == 1 {
            format!("{stem}_{suffix}.{ext}")
        } else {
            format!("{stem}_{suffix}_{counter}.{ext}")
        };
        let cand = parent.join(fname);
        if !cand.exists() {
            return cand;
        }
        counter = counter.saturating_add(1);
    }
}

fn percentile_from_hist(hist: &[u64; 256], total: u64, frac: f64) -> u8 {
    if total == 0 {
        return 0;
    }
    let target = ((total as f64) * frac).round() as u64;
    let mut acc = 0u64;
    for (v, &count) in hist.iter().enumerate() {
        acc = acc.saturating_add(count);
        if acc >= target {
            return v as u8;
        }
    }
    255
}

/// Invert a scanned film negative into a positive image.
/// - `color_mode = "c41"` or `"color"`: removes the orange C-41 film base mask via
///   per-channel 1st/99th percentile black/white point normalization + gamma.
/// - `color_mode = "bw"` or `"monochrome"`: grayscale inversion + contrast stretch.
pub fn invert_negative(
    path_str: &str,
    color_mode: &str,
    gamma: f32,
) -> Result<PhotoProcessReport, CoreError> {
    let src = check_single_photo(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open negative image: {e}")))?;
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let total = u64::from(w) * u64::from(h);
    let safe_gamma = gamma.clamp(0.3, 3.0);
    let mode_norm = color_mode.trim().to_ascii_lowercase();
    let is_bw = matches!(mode_norm.as_str(), "bw" | "b&w" | "mono" | "monochrome");

    let mut out = RgbImage::new(w, h);

    if is_bw {
        let mut hist = [0u64; 256];
        for p in rgb.pixels() {
            let luma = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]))
                .round()
                .clamp(0.0, 255.0) as u8;
            let inv = 255u8.saturating_sub(luma);
            hist[usize::from(inv)] += 1;
        }
        let lo = f32::from(percentile_from_hist(&hist, total, 0.01));
        let hi = f32::from(percentile_from_hist(&hist, total, 0.99)).max(lo + 1.0);
        for (x, y, p) in rgb.enumerate_pixels() {
            let luma =
                (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]))
                    .clamp(0.0, 255.0);
            let inv = 255.0 - luma;
            let norm = ((inv - lo) / (hi - lo)).clamp(0.0, 1.0);
            let corr = (norm.powf(1.0 / safe_gamma) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            out.put_pixel(x, y, Rgb([corr, corr, corr]));
        }
    } else {
        // C-41 color negative: invert each channel and independently stretch 1%..99%
        // so the orange film base mask (high R, medium G, low B in the negative) is neutralized.
        let mut hists = [[0u64; 256]; 3];
        for p in rgb.pixels() {
            for c in 0..3 {
                let inv = 255u8.saturating_sub(p[c]);
                hists[c][usize::from(inv)] += 1;
            }
        }
        let mut lo = [0.0_f32; 3];
        let mut hi = [255.0_f32; 3];
        for c in 0..3 {
            lo[c] = f32::from(percentile_from_hist(&hists[c], total, 0.01));
            hi[c] = f32::from(percentile_from_hist(&hists[c], total, 0.99)).max(lo[c] + 1.0);
        }
        for (x, y, p) in rgb.enumerate_pixels() {
            let mut ch = [0u8; 3];
            for c in 0..3 {
                let inv = 255.0 - f32::from(p[c]);
                let norm = ((inv - lo[c]) / (hi[c] - lo[c])).clamp(0.0, 1.0);
                ch[c] = (norm.powf(1.0 / safe_gamma) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            out.put_pixel(x, y, Rgb(ch));
        }
    }

    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("negative");
    let suffix = if is_bw { "positive_bw" } else { "positive_c41" };
    let out_path = allocate_unique_output(parent, stem, suffix, "png");
    crate::pdf::save_png_preserving_dpi(&image::DynamicImage::ImageRgb8(out), &out_path, src_dpi)?;

    Ok(PhotoProcessReport {
        operation: "invert_negative".to_string(),
        source_path: src.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        width: w,
        height: h,
        notes: format!(
            "mode={}, gamma={:.2}",
            if is_bw { "bw" } else { "c41" },
            safe_gamma
        ),
    })
}

fn estimate_border_rgb(img: &RgbImage) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let mut r_vals = Vec::new();
    let mut g_vals = Vec::new();
    let mut b_vals = Vec::new();
    for x in 0..w {
        for &y in &[0, h.saturating_sub(1)] {
            let p = img.get_pixel(x, y);
            r_vals.push(p[0]);
            g_vals.push(p[1]);
            b_vals.push(p[2]);
        }
    }
    for y in 0..h {
        for &x in &[0, w.saturating_sub(1)] {
            let p = img.get_pixel(x, y);
            r_vals.push(p[0]);
            g_vals.push(p[1]);
            b_vals.push(p[2]);
        }
    }
    r_vals.sort_unstable();
    g_vals.sort_unstable();
    b_vals.sort_unstable();
    let mid = r_vals.len() / 2;
    [
        r_vals.get(mid).copied().unwrap_or(255),
        g_vals.get(mid).copied().unwrap_or(255),
        b_vals.get(mid).copied().unwrap_or(255),
    ]
}

/// Detect and auto-crop multiple photos or mounted 35mm slides from a single flatbed scan.
pub fn split_bed_photos(
    path_str: &str,
    min_area_ratio: f32,
    bg_tolerance: u8,
) -> Result<BedSplitReport, CoreError> {
    let src = check_single_photo(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let full = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open flatbed scan: {e}")))?;
    let (full_w, full_h) = full.dimensions();
    if full_w < 16 || full_h < 16 {
        return Err(CoreError::InvalidParameter(
            "image is too small for flatbed photo detection".to_string(),
        ));
    }

    // Downscale for fast connected-component analysis
    let max_dim = 400u32;
    let small = if full_w > max_dim || full_h > max_dim {
        full.thumbnail(max_dim, max_dim).to_rgb8()
    } else {
        full.to_rgb8()
    };
    let (sw, sh) = small.dimensions();
    let bg = estimate_border_rgb(&small);
    let tol = i32::from(bg_tolerance.max(8));

    let mut mask = vec![false; (sw as usize) * (sh as usize)];
    for (x, y, p) in small.enumerate_pixels() {
        let diff = (i32::from(p[0]) - i32::from(bg[0])).abs()
            + (i32::from(p[1]) - i32::from(bg[1])).abs()
            + (i32::from(p[2]) - i32::from(bg[2])).abs();
        if diff > tol * 2 {
            mask[(y as usize) * (sw as usize) + (x as usize)] = true;
        }
    }

    let mut visited = vec![false; mask.len()];
    let mut boxes: Vec<[u32; 4]> = Vec::new();
    let min_pixels = ((f64::from(sw) * f64::from(sh)) * f64::from(min_area_ratio.clamp(0.005, 0.5)))
        .max(16.0) as usize;

    for sy in 0..sh {
        for sx in 0..sw {
            let start_idx = (sy as usize) * (sw as usize) + (sx as usize);
            if !mask[start_idx] || visited[start_idx] {
                continue;
            }
            let mut queue = VecDeque::new();
            queue.push_back((sx, sy));
            visited[start_idx] = true;
            let mut min_x = sx;
            let mut max_x = sx;
            let mut min_y = sy;
            let mut max_y = sy;
            let mut count = 0usize;

            while let Some((cx, cy)) = queue.pop_front() {
                count += 1;
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);

                let neighbors = [
                    cx.checked_sub(1).map(|nx| (nx, cy)),
                    (cx + 1 < sw).then_some((cx + 1, cy)),
                    cy.checked_sub(1).map(|ny| (cx, ny)),
                    (cy + 1 < sh).then_some((cx, cy + 1)),
                ];
                for nb in neighbors.into_iter().flatten() {
                    let n_idx = (nb.1 as usize) * (sw as usize) + (nb.0 as usize);
                    if mask[n_idx] && !visited[n_idx] {
                        visited[n_idx] = true;
                        queue.push_back(nb);
                    }
                }
            }

            if count >= min_pixels {
                boxes.push([min_x, min_y, max_x + 1, max_y + 1]);
            }
        }
    }

    // Sort top-to-bottom, left-to-right
    boxes.sort_by_key(|b| (b[1] / 16, b[0]));

    let scale_x = f64::from(full_w) / f64::from(sw);
    let scale_y = f64::from(full_h) / f64::from(sh);
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("bed");

    let mut crops = Vec::with_capacity(boxes.len());
    for (idx, b) in boxes.iter().enumerate() {
        let x0 = ((f64::from(b[0]) * scale_x).floor() as u32).min(full_w.saturating_sub(1));
        let y0 = ((f64::from(b[1]) * scale_y).floor() as u32).min(full_h.saturating_sub(1));
        let x1 = ((f64::from(b[2]) * scale_x).ceil() as u32).min(full_w);
        let y1 = ((f64::from(b[3]) * scale_y).ceil() as u32).min(full_h);
        let cw = x1.saturating_sub(x0);
        let ch = y1.saturating_sub(y0);
        if cw < 4 || ch < 4 {
            continue;
        }
        let cropped = full.crop_imm(x0, y0, cw, ch);
        let suffix = format!("photo_{:02}", idx + 1);
        let out_path = allocate_unique_output(parent, stem, &suffix, "png");
        crate::pdf::save_png_preserving_dpi(&cropped, &out_path, src_dpi)?;
        crops.push(BedPhotoCrop {
            index: idx + 1,
            bbox: [x0, y0, x1, y1],
            width: cw,
            height: ch,
            output_path: out_path.to_string_lossy().into_owned(),
        });
    }

    Ok(BedSplitReport {
        source_path: src.to_string_lossy().into_owned(),
        detected_background_rgb: bg,
        crops,
    })
}

/// Apply a per-channel median despeckle filter to reduce dust and scratch spots on archival scans.
pub fn despeckle_photo(path_str: &str, radius: u32) -> Result<PhotoProcessReport, CoreError> {
    let src = check_single_photo(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open photo: {e}")))?;
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let r = radius.clamp(1, 2) as i32;
    let mut out = RgbImage::new(w, h);
    let mut window_r = Vec::with_capacity(25);
    let mut window_g = Vec::with_capacity(25);
    let mut window_b = Vec::with_capacity(25);

    for y in 0..h {
        for x in 0..w {
            window_r.clear();
            window_g.clear();
            window_b.clear();
            for dy in -r..=r {
                let ny = (y as i32 + dy).clamp(0, (h as i32) - 1) as u32;
                for dx in -r..=r {
                    let nx = (x as i32 + dx).clamp(0, (w as i32) - 1) as u32;
                    let p = rgb.get_pixel(nx, ny);
                    window_r.push(p[0]);
                    window_g.push(p[1]);
                    window_b.push(p[2]);
                }
            }
            window_r.sort_unstable();
            window_g.sort_unstable();
            window_b.sort_unstable();
            let mid = window_r.len() / 2;
            out.put_pixel(x, y, Rgb([window_r[mid], window_g[mid], window_b[mid]]));
        }
    }

    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("photo");
    let out_path = allocate_unique_output(parent, stem, "despeckled", "png");
    crate::pdf::save_png_preserving_dpi(&image::DynamicImage::ImageRgb8(out), &out_path, src_dpi)?;

    Ok(PhotoProcessReport {
        operation: "despeckle".to_string(),
        source_path: src.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        width: w,
        height: h,
        notes: format!("median radius={r}"),
    })
}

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

/// Infrared dust & scratch removal (VueScan / Digital ICE style) for dye-based C-41 and E-6 films.
/// Accepts either a paired RGB image + `ir_path`, or a 4-channel RGBI image when `alpha_is_ir` is true.
/// Normal transparent RGBA PNGs are refused unless `alpha_is_ir` is explicitly set.
/// Uses a DPI-scaled summed-area table background estimate and full inward wavefront inpainting
/// so both small specks and larger dust blobs are removed while clean regions stay untouched.
pub fn ir_clean_photo(
    path_str: &str,
    ir_path: Option<&str>,
    strength: &str,
    alpha_is_ir: bool,
) -> Result<PhotoProcessReport, CoreError> {
    let src = check_single_photo(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open scan: {e}")))?;
    let (w, h) = img.dimensions();
    let mut rgb = img.to_rgb8();

    let ir_plane: Vec<u8> = match ir_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(irp) => {
            let ir_src = check_single_photo(irp)?;
            let ir_img = image::open(&ir_src)
                .map_err(|e| CoreError::Processing(format!("failed to open IR channel: {e}")))?
                .to_luma8();
            if ir_img.dimensions() != (w, h) {
                return Err(CoreError::InvalidParameter(format!(
                    "IR channel dimensions {:?} do not match RGB image {:?}",
                    ir_img.dimensions(),
                    (w, h)
                )));
            }
            ir_img.into_raw()
        }
        None => {
            if !alpha_is_ir || !img.color().has_alpha() {
                return Err(CoreError::InvalidParameter(
                    "pass ir_path for a paired monochrome IR scan, or set alpha_is_ir=true for a 4-channel RGBI file (normal transparent PNGs are not treated as IR)"
                        .to_string(),
                ));
            }
            img.to_rgba8().pixels().map(|p| p[3]).collect()
        }
    };

    let (drop_thresh, dilate_r) = match strength.trim().to_ascii_lowercase().as_str() {
        "light" => (28i32, 0i32),
        "heavy" => (11i32, 1i32),
        _ => (18i32, 1i32), // medium
    };

    // O(W*H) summed-area table for DPI-scaled local background estimation
    let wu = w as usize;
    let hu = h as usize;
    let stride = wu + 1;
    let mut sat = vec![0u64; (hu + 1) * stride];
    for y in 0..hu {
        let mut row_sum = 0u64;
        for x in 0..wu {
            row_sum += u64::from(ir_plane[y * wu + x]);
            sat[(y + 1) * stride + (x + 1)] = sat[y * stride + (x + 1)] + row_sum;
        }
    }

    let dpi_val = src_dpi
        .map_or(300.0, |(x, y)| x.max(y))
        .clamp(150.0, 4800.0);
    let bg_r = ((dpi_val / 300.0) * 32.0).round().clamp(32.0, 96.0) as i32;

    let mut raw_mask = vec![false; wu * hu];
    for y in 0..hu {
        let y0 = (y as i32 - bg_r).max(0) as usize;
        let y1 = (y as i32 + bg_r).min((hu as i32) - 1) as usize;
        for x in 0..wu {
            let x0 = (x as i32 - bg_r).max(0) as usize;
            let x1 = (x as i32 + bg_r).min((wu as i32) - 1) as usize;
            let area = ((y1 - y0 + 1) * (x1 - x0 + 1)) as u64;
            let sum = sat[(y1 + 1) * stride + (x1 + 1)] + sat[y0 * stride + x0]
                - sat[y0 * stride + (x1 + 1)]
                - sat[(y1 + 1) * stride + x0];
            let mean = (sum / area.max(1)) as i32;
            let idx = y * wu + x;
            if mean - i32::from(ir_plane[idx]) > drop_thresh {
                raw_mask[idx] = true;
            }
        }
    }

    let mut mask = raw_mask.clone();
    if dilate_r > 0 {
        for y in 0..h {
            for x in 0..w {
                let idx = (y as usize) * wu + (x as usize);
                if !raw_mask[idx] {
                    continue;
                }
                for dy in -dilate_r..=dilate_r {
                    let ny = (y as i32 + dy).clamp(0, (h as i32) - 1) as u32;
                    for dx in -dilate_r..=dilate_r {
                        let nx = (x as i32 + dx).clamp(0, (w as i32) - 1) as u32;
                        mask[(ny as usize) * wu + (nx as usize)] = true;
                    }
                }
            }
        }
    }

    let defect_pixels = mask.iter().filter(|&&m| m).count();

    // Full inward wavefront inpainting until every reachable masked pixel is filled
    let mut unresolved = mask;
    let mut remaining: Vec<(u32, u32, usize)> = Vec::with_capacity(defect_pixels);
    for y in 0..h {
        for x in 0..w {
            let idx = (y as usize) * wu + (x as usize);
            if unresolved[idx] {
                remaining.push((x, y, idx));
            }
        }
    }

    let mut filled_pixels = 0usize;
    while !remaining.is_empty() {
        let mut newly_filled: Vec<(u32, u32, usize, Rgb<u8>)> = Vec::new();
        let mut still_remaining: Vec<(u32, u32, usize)> = Vec::new();
        for &(x, y, idx) in &remaining {
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            let mut cnt = 0u32;
            for dy in -1i32..=1 {
                let ny = (y as i32 + dy).clamp(0, (h as i32) - 1) as u32;
                for dx in -1i32..=1 {
                    let nx = (x as i32 + dx).clamp(0, (w as i32) - 1) as u32;
                    let nidx = (ny as usize) * wu + (nx as usize);
                    if !unresolved[nidx] {
                        let p = rgb.get_pixel(nx, ny);
                        sr += u32::from(p[0]);
                        sg += u32::from(p[1]);
                        sb += u32::from(p[2]);
                        cnt += 1;
                    }
                }
            }
            if let (Some(r), Some(g), Some(b)) = (
                sr.checked_div(cnt),
                sg.checked_div(cnt),
                sb.checked_div(cnt),
            ) {
                newly_filled.push((x, y, idx, Rgb([r as u8, g as u8, b as u8])));
            } else {
                still_remaining.push((x, y, idx));
            }
        }
        if newly_filled.is_empty() {
            break;
        }
        filled_pixels += newly_filled.len();
        for (x, y, idx, px) in newly_filled {
            rgb.put_pixel(x, y, px);
            unresolved[idx] = false;
        }
        remaining = still_remaining;
    }

    let unfilled_pixels = defect_pixels.saturating_sub(filled_pixels);
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("slide");
    let out_path = allocate_unique_output(parent, stem, "ir_clean", "png");
    crate::pdf::save_png_preserving_dpi(&image::DynamicImage::ImageRgb8(rgb), &out_path, src_dpi)?;

    Ok(PhotoProcessReport {
        operation: "ir_clean".to_string(),
        source_path: src.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        width: w,
        height: h,
        notes: format!(
            "strength={}, detected={}, inpainted={}, unfilled={} (C-41/E-6 dye films only; not for silver B&W or Kodachrome)",
            strength.trim(),
            defect_pixels,
            filled_pixels,
            unfilled_pixels
        ),
    })
}

/// Restore color-faded archival slides and prints (removes magenta/cyan aging casts via
/// per-channel 1%..99% alignment blended with the original by `strength`).
pub fn restore_fading_photo(
    path_str: &str,
    strength: f32,
) -> Result<PhotoProcessReport, CoreError> {
    let src = check_single_photo(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let rgb = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open photo: {e}")))?
        .to_rgb8();
    let (w, h) = rgb.dimensions();
    let total = u64::from(w) * u64::from(h);
    let alpha = strength.clamp(0.1, 1.0);

    let mut hists = [[0u64; 256]; 3];
    for p in rgb.pixels() {
        for c in 0..3 {
            hists[c][usize::from(p[c])] += 1;
        }
    }
    let mut lo = [0.0_f32; 3];
    let mut hi = [255.0_f32; 3];
    for c in 0..3 {
        lo[c] = f32::from(percentile_from_hist(&hists[c], total, 0.01));
        hi[c] = f32::from(percentile_from_hist(&hists[c], total, 0.99)).max(lo[c] + 1.0);
    }

    let mut out = RgbImage::new(w, h);
    for (x, y, p) in rgb.enumerate_pixels() {
        let mut ch = [0u8; 3];
        for c in 0..3 {
            let orig = f32::from(p[c]);
            let stretched = ((orig - lo[c]) / (hi[c] - lo[c])).clamp(0.0, 1.0) * 255.0;
            let blended = orig * (1.0 - alpha) + stretched * alpha;
            ch[c] = blended.round().clamp(0.0, 255.0) as u8;
        }
        out.put_pixel(x, y, Rgb(ch));
    }

    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("slide");
    let out_path = allocate_unique_output(parent, stem, "restored", "png");
    crate::pdf::save_png_preserving_dpi(&image::DynamicImage::ImageRgb8(out), &out_path, src_dpi)?;

    Ok(PhotoProcessReport {
        operation: "restore_fading".to_string(),
        source_path: src.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        width: w,
        height: h,
        notes: format!("strength={alpha:.2}"),
    })
}

/// Edge-preserving bilateral-style film grain reduction (`light`, `medium`, `heavy`).
pub fn reduce_grain_photo(path_str: &str, strength: &str) -> Result<PhotoProcessReport, CoreError> {
    let src = check_single_photo(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let rgb = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open photo: {e}")))?
        .to_rgb8();
    let (w, h) = rgb.dimensions();

    let sigma_color: i32 = match strength.trim().to_ascii_lowercase().as_str() {
        "light" => 18,
        "heavy" => 48,
        _ => 32, // medium
    };

    let mut out = RgbImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let center = rgb.get_pixel(x, y);
            let mut sr = 0i32;
            let mut sg = 0i32;
            let mut sb = 0i32;
            let mut cnt = 0i32;
            for dy in -1i32..=1 {
                let ny = (y as i32 + dy).clamp(0, (h as i32) - 1) as u32;
                for dx in -1i32..=1 {
                    let nx = (x as i32 + dx).clamp(0, (w as i32) - 1) as u32;
                    let p = rgb.get_pixel(nx, ny);
                    let dist = (i32::from(p[0]) - i32::from(center[0]))
                        .abs()
                        .max((i32::from(p[1]) - i32::from(center[1])).abs())
                        .max((i32::from(p[2]) - i32::from(center[2])).abs());
                    if dist <= sigma_color {
                        sr += i32::from(p[0]);
                        sg += i32::from(p[1]);
                        sb += i32::from(p[2]);
                        cnt += 1;
                    }
                }
            }
            let c = cnt.max(1);
            out.put_pixel(x, y, Rgb([(sr / c) as u8, (sg / c) as u8, (sb / c) as u8]));
        }
    }

    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("slide");
    let out_path = allocate_unique_output(parent, stem, "degrained", "png");
    crate::pdf::save_png_preserving_dpi(&image::DynamicImage::ImageRgb8(out), &out_path, src_dpi)?;

    Ok(PhotoProcessReport {
        operation: "reduce_grain".to_string(),
        source_path: src.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        width: w,
        height: h,
        notes: format!(
            "strength={} (edge threshold={sigma_color})",
            strength.trim()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invert_c41_negative_removes_orange_mask_and_inverts() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_neg_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let neg_p = dir.join("film.png");

        // Synthetic C-41 negative: left half is orange film base (bright in negative -> dark positive),
        // right half is exposed highlight (dark in negative -> bright positive).
        let mut img = RgbImage::new(64, 32);
        for y in 0..32 {
            for x in 0..64 {
                if x < 32 {
                    img.put_pixel(x, y, Rgb([230, 150, 90]));
                } else {
                    img.put_pixel(x, y, Rgb([40, 25, 15]));
                }
            }
        }
        assert!(img.save(&neg_p).is_ok());

        let rep = invert_negative(&neg_p.to_string_lossy(), "c41", 1.0)?;
        let pos = image::open(&rep.output_path)
            .map_err(|e| CoreError::Processing(e.to_string()))?
            .to_rgb8();
        let left_px = pos.get_pixel(8, 16);
        let right_px = pos.get_pixel(48, 16);
        assert!(left_px[0] < 30 && left_px[1] < 30 && left_px[2] < 30);
        assert!(right_px[0] > 220 && right_px[1] > 220 && right_px[2] > 220);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn split_bed_photos_extracts_multiple_frames_from_flatbed() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_bed_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let bed_p = dir.join("flatbed.png");

        let mut img = RgbImage::from_pixel(200, 120, Rgb([250, 250, 250]));
        for y in 15..95 {
            for x in 15..85 {
                img.put_pixel(x, y, Rgb([40, 90, 160]));
            }
            for x in 115..185 {
                img.put_pixel(x, y, Rgb([170, 80, 50]));
            }
        }
        assert!(img.save(&bed_p).is_ok());

        let rep = split_bed_photos(&bed_p.to_string_lossy(), 0.05, 20)?;
        assert_eq!(rep.crops.len(), 2);
        assert!(Path::new(&rep.crops[0].output_path).is_file());
        assert!(Path::new(&rep.crops[1].output_path).is_file());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn despeckle_removes_isolated_dust_spike() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_dsp_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("slide.png");

        let mut img = RgbImage::from_pixel(16, 16, Rgb([80, 80, 80]));
        img.put_pixel(8, 8, Rgb([255, 255, 255]));
        assert!(img.save(&p).is_ok());

        let rep = despeckle_photo(&p.to_string_lossy(), 1)?;
        let clean = image::open(&rep.output_path)
            .map_err(|e| CoreError::Processing(e.to_string()))?
            .to_rgb8();
        assert_eq!(*clean.get_pixel(8, 8), Rgb([80, 80, 80]));

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn send_to_photocraft_stages_lossless_copy_and_sidecar() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_pc_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let img_p = dir.join("slide01.png");
        let handoff = dir.join("handoff");
        assert!(RgbImage::from_pixel(16, 16, Rgb([120, 140, 160]))
            .save(&img_p)
            .is_ok());

        let r1 = send_to_photocraft(
            &img_p.to_string_lossy(),
            Some("Holiday 1998"),
            Some(2400),
            Some("slide"),
            Some(&handoff.to_string_lossy()),
        )?;
        let r2 = send_to_photocraft(
            &img_p.to_string_lossy(),
            Some("Holiday 1998"),
            Some(2400),
            Some("slide"),
            Some(&handoff.to_string_lossy()),
        )?;
        assert!(Path::new(&r1.staged_image_path).is_file());
        assert!(Path::new(&r1.metadata_path).is_file());
        assert_ne!(r1.staged_image_path, r2.staged_image_path);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn ir_clean_removes_dust_marked_in_ir_channel_while_preserving_detail() -> Result<(), CoreError>
    {
        let dir = std::env::temp_dir().join(format!("ocrcraft_ir_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let rgbi_p = dir.join("slide_rgbi.png");

        // 24x24 RGBI image: uniform blue sky (60, 120, 200) with IR=240.
        // At (10, 10): dust speck (RGB=250,250,250 AND IR=40 -> dark in IR -> MUST be inpainted).
        // At (18, 18): real bright star (RGB=250,250,250 AND IR=240 -> clean in IR -> MUST stay).
        let mut img = image::RgbaImage::from_pixel(24, 24, image::Rgba([60, 120, 200, 240]));
        img.put_pixel(10, 10, image::Rgba([250, 250, 250, 40]));
        img.put_pixel(18, 18, image::Rgba([250, 250, 250, 240]));
        assert!(img.save(&rgbi_p).is_ok());

        // Normal RGBA PNG must be refused unless alpha_is_ir = true
        assert!(ir_clean_photo(&rgbi_p.to_string_lossy(), None, "light", false).is_err());

        let rep = ir_clean_photo(&rgbi_p.to_string_lossy(), None, "light", true)?;
        let cleaned = image::open(&rep.output_path)
            .map_err(|e| CoreError::Processing(e.to_string()))?
            .to_rgb8();
        // Dust speck at (10, 10) must be replaced with sky color (~60, 120, 200)
        assert_eq!(*cleaned.get_pixel(10, 10), Rgb([60, 120, 200]));
        // Real star at (18, 18) must be untouched!
        assert_eq!(*cleaned.get_pixel(18, 18), Rgb([250, 250, 250]));

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn ir_clean_removes_all_five_dust_spot_sizes_and_preserves_clean_image() -> Result<(), CoreError>
    {
        let dir = std::env::temp_dir().join(format!("ocrcraft_t4_ir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);

        // Clean image comes back completely unchanged
        let clean_p = dir.join("clean.png");
        let clean_img = image::RgbaImage::from_pixel(120, 120, image::Rgba([180, 190, 200, 240]));
        assert!(clean_img.save(&clean_p).is_ok());
        let clean_rep = ir_clean_photo(&clean_p.to_string_lossy(), None, "medium", true)?;
        let clean_out = image::open(&clean_rep.output_path)
            .map_err(|e| CoreError::Processing(e.to_string()))?
            .to_rgb8();
        for p in clean_out.pixels() {
            assert_eq!(*p, Rgb([180, 190, 200]));
        }

        // All 5 dust spot sizes: 2x2, 5x5, 9x9, 15x15, 30x30
        for size in [2u32, 5, 9, 15, 30] {
            let p = dir.join(format!("spot_{size}.png"));
            let mut img = image::RgbaImage::from_pixel(120, 120, image::Rgba([180, 190, 200, 240]));
            let start = (120 - size) / 2;
            for y in start..(start + size) {
                for x in start..(start + size) {
                    img.put_pixel(x, y, image::Rgba([15, 15, 15, 20]));
                }
            }
            assert!(img.save(&p).is_ok());

            let rep = ir_clean_photo(&p.to_string_lossy(), None, "medium", true)?;
            assert!(
                rep.notes.contains("unfilled=0"),
                "spot {size}x{size} should have 0 unfilled pixels: {}",
                rep.notes
            );
            let out = image::open(&rep.output_path)
                .map_err(|e| CoreError::Processing(e.to_string()))?
                .to_rgb8();
            let mut still_dark = 0usize;
            for y in start..(start + size) {
                for x in start..(start + size) {
                    if out.get_pixel(x, y)[0] < 150 {
                        still_dark += 1;
                    }
                }
            }
            assert_eq!(
                still_dark, 0,
                "spot {size}x{size} still had {still_dark} dark pixels after IR clean"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn restore_fading_and_reduce_grain_and_lightcraft_handoff_work() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_vs_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let slide_p = dir.join("faded.png");

        // Left half dark, right half bright, strong magenta fade cast
        let mut img = RgbImage::new(32, 16);
        for y in 0..16 {
            for x in 0..32 {
                if x < 16 {
                    img.put_pixel(x, y, Rgb([120, 40, 110]));
                } else {
                    img.put_pixel(x, y, Rgb([230, 140, 220]));
                }
            }
        }
        assert!(img.save(&slide_p).is_ok());

        let rest = restore_fading_photo(&slide_p.to_string_lossy(), 1.0)?;
        assert!(Path::new(&rest.output_path).is_file());

        let degrained = reduce_grain_photo(&rest.output_path, "medium")?;
        assert!(Path::new(&degrained.output_path).is_file());

        let handoff = dir.join("lc_handoff");
        let lc = send_to_lightcraft(
            &degrained.output_path,
            Some("OpticFilm Slide 01"),
            Some(3600),
            Some("e6_slide"),
            Some(&handoff.to_string_lossy()),
        )?;
        assert!(Path::new(&lc.staged_image_path).is_file());
        assert!(Path::new(&lc.metadata_path).is_file());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
