//! Small-angle slant deskew for scanned pages using horizontal projection-profile variance
//! and bilinear rotation, preserving source DPI metadata.

use std::path::{Path, PathBuf};

use image::{DynamicImage, GenericImageView, GrayImage, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

use crate::page_images::refuse_many_pages;
use crate::paths::plain_path;
use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeskewReport {
    pub source_path: String,
    pub output_path: String,
    /// Detected clockwise slant angle in degrees; counter-rotated by `-detected_angle_deg`.
    pub detected_angle_deg: f32,
    pub applied: bool,
    pub width: u32,
    pub height: u32,
}

fn derived_deskew_path(src: &Path) -> PathBuf {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let mut counter: u32 = 1;
    loop {
        let name = if counter == 1 {
            format!("{stem}_deskewed.{ext}")
        } else {
            format!("{stem}_deskewed_{counter}.{ext}")
        };
        let cand = src.with_file_name(name);
        if !cand.exists() {
            return cand;
        }
        counter = counter.saturating_add(1);
    }
}

/// Collect downsampled dark ink pixel coordinates centered around the image midpoint.
fn collect_ink_points(gray: &GrayImage) -> Vec<(f32, f32)> {
    let (w, h) = gray.dimensions();
    let step = (w.max(h) / 400).max(1);
    let mut sum = 0u64;
    let mut count = 0u64;
    for y in (0..h).step_by(step as usize) {
        for x in (0..w).step_by(step as usize) {
            sum += u64::from(gray.get_pixel(x, y).0[0]);
            count += 1;
        }
    }
    let mean = sum.checked_div(count).map_or(200, |v| v as u8);
    let thresh = mean.saturating_sub(35).clamp(60, 210);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let mut pts = Vec::new();
    for y in (0..h).step_by(step as usize) {
        for x in (0..w).step_by(step as usize) {
            if gray.get_pixel(x, y).0[0] < thresh {
                pts.push((x as f32 - cx, y as f32 - cy));
            }
        }
    }
    pts
}

/// Score a candidate counter-rotation angle by horizontal row-projection energy.
/// Sharper horizontal text lines produce higher sum-of-squares across row bins.
fn projection_score(points: &[(f32, f32)], angle_deg: f32, bin_size: f32, bins: usize) -> f64 {
    let rad = (-angle_deg).to_radians();
    let (sin_a, cos_a) = rad.sin_cos();
    let mut hist = vec![0u32; bins];
    let half = bins as f32 * 0.5;
    for &(x, y) in points {
        let ry = x * sin_a + y * cos_a;
        let idx = (ry / bin_size + half).floor() as isize;
        if idx >= 0 && (idx as usize) < bins {
            hist[idx as usize] = hist[idx as usize].saturating_add(1);
        }
    }
    hist.iter()
        .map(|&v| {
            let f = f64::from(v);
            f * f
        })
        .sum()
}

/// Estimate clockwise slant angle in `[-max_angle, +max_angle]` degrees.
pub fn estimate_slant_degrees(gray: &GrayImage, max_angle_deg: f32) -> f32 {
    let points = collect_ink_points(gray);
    if points.len() < 40 {
        return 0.0;
    }
    let (w, h) = gray.dimensions();
    let max_a = max_angle_deg.clamp(1.0, 20.0);
    let diag = ((w as f32).hypot(h as f32)).max(1.0);
    let bin_size = (diag / 240.0).max(1.0);
    let bins = (diag / bin_size).ceil() as usize + 4;

    let mut best_angle = 0.0f32;
    let mut best_score = projection_score(&points, 0.0, bin_size, bins);

    let steps = (max_a * 2.0).round() as i32;
    for k in -steps..=steps {
        let a = k as f32 * 0.5;
        let s = projection_score(&points, a, bin_size, bins);
        if s > best_score {
            best_score = s;
            best_angle = a;
        }
    }

    let coarse = best_angle;
    for k in -5..=5 {
        let a = (coarse + k as f32 * 0.1).clamp(-max_a, max_a);
        let s = projection_score(&points, a, bin_size, bins);
        if s > best_score {
            best_score = s;
            best_angle = a;
        }
    }
    best_angle
}

fn rotate_rgb_bilinear(src: &RgbImage, angle_deg: f32) -> RgbImage {
    let (w, h) = src.dimensions();
    let mut out = RgbImage::from_pixel(w, h, Rgb([255, 255, 255]));
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    // Inverse mapping: for each output pixel, sample input rotated by +angle_deg.
    let rad = angle_deg.to_radians();
    let (sin_a, cos_a) = rad.sin_cos();

    for y in 0..h {
        let dy = y as f32 - cy;
        for x in 0..w {
            let dx = x as f32 - cx;
            let sx = dx * cos_a - dy * sin_a + cx;
            let sy = dx * sin_a + dy * cos_a + cy;
            if sx < 0.0 || sy < 0.0 || sx >= (w - 1) as f32 || sy >= (h - 1) as f32 {
                continue;
            }
            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;
            let p00 = src.get_pixel(x0, y0).0;
            let p10 = src.get_pixel(x0 + 1, y0).0;
            let p01 = src.get_pixel(x0, y0 + 1).0;
            let p11 = src.get_pixel(x0 + 1, y0 + 1).0;
            let mut rgb = [0u8; 3];
            for c in 0..3 {
                let top = f32::from(p00[c]) * (1.0 - fx) + f32::from(p10[c]) * fx;
                let bot = f32::from(p01[c]) * (1.0 - fx) + f32::from(p11[c]) * fx;
                rgb[c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
            out.put_pixel(x, y, Rgb(rgb));
        }
    }
    out
}

/// Detect and correct small-angle slant (up to `max_angle_deg`, default 12 degrees) on a scanned
/// page, writing a non-overwriting `_deskewed` image preserving source DPI.
pub fn deskew_image(path_str: &str, max_angle_deg: f32) -> Result<DeskewReport, CoreError> {
    let trimmed = plain_path(path_str, "path")?;
    let src = PathBuf::from(trimmed);
    if !src.exists() {
        return Err(CoreError::NotFound(format!("image not found: {trimmed}")));
    }
    refuse_many_pages(&src)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let (w, h) = img.dimensions();
    let angle = estimate_slant_degrees(&img.to_luma8(), max_angle_deg);
    let applied = angle.abs() >= 0.25;
    let out_img = if applied {
        DynamicImage::ImageRgb8(rotate_rgb_bilinear(&img.to_rgb8(), angle))
    } else {
        img
    };
    let out = derived_deskew_path(&src);
    crate::pdf::save_png_preserving_dpi(&out_img, &out, src_dpi)?;
    Ok(DeskewReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: out.to_string_lossy().into_owned(),
        detected_angle_deg: (angle * 100.0).round() / 100.0,
        applied,
        width: w,
        height: h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deskew_detects_and_corrects_six_degree_slant() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_deskew_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(e.to_string()))?;

        // Draw crisp horizontal text-like lines, then tilt by +6 degrees clockwise.
        let mut flat = RgbImage::from_pixel(400, 300, Rgb([255, 255, 255]));
        for row_idx in 0..8u32 {
            let y0 = 40 + row_idx * 28;
            for y in y0..(y0 + 6) {
                for x in 50..350 {
                    if (x / 18) % 5 != 4 {
                        flat.put_pixel(x, y, Rgb([20, 20, 20]));
                    }
                }
            }
        }
        let tilted = rotate_rgb_bilinear(&flat, -6.0);
        let src = dir.join("tilted.png");
        tilted
            .save(&src)
            .map_err(|e| CoreError::Processing(e.to_string()))?;

        let rep = deskew_image(&src.to_string_lossy(), 12.0)?;
        assert!(rep.applied, "expected deskew to apply: {rep:?}");
        assert!(
            (rep.detected_angle_deg - 6.0).abs() <= 1.5,
            "expected ~6 deg slant, got {}",
            rep.detected_angle_deg
        );
        assert!(Path::new(&rep.output_path).is_file());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
