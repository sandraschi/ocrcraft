use std::collections::VecDeque;
use std::path::{Path, PathBuf};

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

pub(crate) fn check_safe_input(raw: &str) -> Result<PathBuf, CoreError> {
    let trimmed = plain_path(raw, "path")?;
    let p = PathBuf::from(trimmed);
    if !p.is_file() {
        return Err(CoreError::NotFound(format!("image not found: {trimmed}")));
    }
    Ok(p)
}

/// The same for commands that open the picture and would only see its first page.
pub(crate) fn check_single_photo(raw: &str) -> Result<PathBuf, CoreError> {
    let path = check_safe_input(raw)?;
    crate::page_images::refuse_many_pages(&path)?;
    Ok(path)
}

pub(crate) fn allocate_unique_output(
    parent: &Path,
    stem: &str,
    suffix: &str,
    ext: &str,
) -> PathBuf {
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

pub(crate) fn percentile_from_hist(hist: &[u64; 256], total: u64, frac: f64) -> u8 {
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

pub use crate::photo_handoff::{send_to_lightcraft, send_to_photocraft};
pub use crate::photo_restore::{ir_clean_photo, reduce_grain_photo, restore_fading_photo};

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
