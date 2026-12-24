use std::path::{Path, PathBuf};

use image::{GenericImageView, GrayImage, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RotateReport {
    pub source_path: String,
    pub output_path: String,
    pub degrees: u16,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplitSpreadReport {
    pub source_path: String,
    pub split_x: u32,
    pub left_path: String,
    pub right_path: String,
    pub left_size: [u32; 2],
    pub right_size: [u32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanShadowReport {
    pub source_path: String,
    pub output_path: String,
    pub radius: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlankPageReport {
    pub source_path: String,
    pub is_blank: bool,
    pub ink_ratio: f64,
    pub variance: f64,
    pub ink_threshold: f64,
}

fn validate_path(raw: &str) -> Result<PathBuf, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(CoreError::InvalidParameter(
            "path must be non-empty and must not contain '..'".to_string(),
        ));
    }
    let path = PathBuf::from(trimmed);
    if !path.exists() {
        return Err(CoreError::NotFound(format!("image not found: {trimmed}")));
    }
    Ok(path)
}

fn derived_path(src: &Path, suffix: &str) -> PathBuf {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let mut counter: u32 = 1;
    loop {
        let name = if counter == 1 {
            format!("{stem}_{suffix}.{ext}")
        } else {
            format!("{stem}_{suffix}_{counter}.{ext}")
        };
        let candidate = src.with_file_name(name);
        if !candidate.exists() {
            return candidate;
        }
        counter = counter.saturating_add(1);
    }
}

pub fn rotate_image(path_str: &str, degrees: u16) -> Result<RotateReport, CoreError> {
    let src = validate_path(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let norm_deg = degrees % 360;
    let rotated = match norm_deg {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        0 => img,
        other => {
            return Err(CoreError::InvalidParameter(format!(
                "degrees must be 0, 90, 180, or 270 (got {other})"
            )));
        }
    };
    let out_dpi = match (src_dpi, norm_deg) {
        (Some((dx, dy)), 90 | 270) => Some((dy, dx)),
        (d, _) => d,
    };
    let out = derived_path(&src, "rotated");
    crate::pdf::save_png_preserving_dpi(&rotated, &out, out_dpi)?;
    let (w, h) = rotated.dimensions();
    Ok(RotateReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: out.to_string_lossy().into_owned(),
        degrees: degrees % 360,
        width: w,
        height: h,
    })
}

pub fn split_facing_pages(
    path_str: &str,
    gutter_search_ratio: f32,
    trim_margin_px: u32,
) -> Result<SplitSpreadReport, CoreError> {
    let src = validate_path(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let (w, h) = img.dimensions();
    if w < 100 || h < 20 {
        return Err(CoreError::InvalidParameter(
            "image too small to split as a facing-page spread".to_string(),
        ));
    }

    let gray = img.to_luma8();
    let ratio = gutter_search_ratio.clamp(0.05, 0.45);
    let half_band = ((w as f32 * ratio) / 2.0).max(10.0) as u32;
    let cx = w / 2;
    let start_x = cx.saturating_sub(half_band).max(10);
    let end_x = (cx + half_band).min(w.saturating_sub(10));

    let mut col_means = Vec::with_capacity((end_x - start_x) as usize);
    for x in start_x..end_x {
        let mut sum: u64 = 0;
        for y in 0..h {
            sum += u64::from(gray.get_pixel(x, y).0[0]);
        }
        col_means.push(sum as f64 / f64::from(h));
    }

    let mut best_offset = col_means.len() / 2;
    let mut best_val = f64::MAX;
    let win = 5usize;
    for i in 0..col_means.len() {
        let lo = i.saturating_sub(win);
        let hi = (i + win + 1).min(col_means.len());
        let avg = col_means[lo..hi].iter().sum::<f64>() / ((hi - lo) as f64);
        if avg < best_val {
            best_val = avg;
            best_offset = i;
        }
    }

    let split_x = start_x + best_offset as u32;
    let left_w = split_x.saturating_sub(trim_margin_px).max(1);
    let right_x = (split_x + trim_margin_px).min(w.saturating_sub(1));
    let right_w = w.saturating_sub(right_x).max(1);

    let left = img.crop_imm(0, 0, left_w, h);
    let right = img.crop_imm(right_x, 0, right_w, h);
    let left_path = derived_path(&src, "left");
    let right_path = derived_path(&src, "right");

    crate::pdf::save_png_preserving_dpi(&left, &left_path, src_dpi)?;
    crate::pdf::save_png_preserving_dpi(&right, &right_path, src_dpi)?;

    Ok(SplitSpreadReport {
        source_path: src.to_string_lossy().into_owned(),
        split_x,
        left_path: left_path.to_string_lossy().into_owned(),
        right_path: right_path.to_string_lossy().into_owned(),
        left_size: [left_w, h],
        right_size: [right_w, h],
    })
}

pub fn remove_gutter_shadow(path_str: &str, radius: u32) -> Result<CleanShadowReport, CoreError> {
    let src = validate_path(path_str)?;
    let src_dpi = crate::pdf::read_file_dpi(&src);
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let r = radius.clamp(3, 31) as i32;

    // Estimate local bright background per pixel via strided max-neighborhood and divide
    let mut out = RgbImage::new(w, h);
    let step = (r / 3).max(1);
    for y in 0..h {
        for x in 0..w {
            let mut bg = [1u8; 3];
            let y0 = (y as i32 - r).max(0) as u32;
            let y1 = (y as i32 + r).min(h as i32 - 1) as u32;
            let x0 = (x as i32 - r).max(0) as u32;
            let x1 = (x as i32 + r).min(w as i32 - 1) as u32;

            let mut sy = y0;
            while sy <= y1 {
                let mut sx = x0;
                while sx <= x1 {
                    let p = rgb.get_pixel(sx, sy).0;
                    for c in 0..3 {
                        if p[c] > bg[c] {
                            bg[c] = p[c];
                        }
                    }
                    sx += step as u32;
                }
                sy += step as u32;
            }
            let cur = rgb.get_pixel(x, y).0;
            let mut norm = [0u8; 3];
            for c in 0..3 {
                let v = (f32::from(cur[c]) / f32::from(bg[c].max(1)) * 255.0).clamp(0.0, 255.0);
                norm[c] = v as u8;
            }
            out.put_pixel(x, y, Rgb(norm));
        }
    }

    let out_path = derived_path(&src, "clean");
    crate::pdf::save_png_preserving_dpi(&image::DynamicImage::ImageRgb8(out), &out_path, src_dpi)?;

    Ok(CleanShadowReport {
        source_path: src.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        radius: r as u32,
    })
}

pub fn is_blank_page(path_str: &str, ink_threshold: f64) -> Result<BlankPageReport, CoreError> {
    let src = validate_path(path_str)?;
    let img = image::open(&src)
        .map_err(|e| CoreError::Processing(format!("failed to open image: {e}")))?;
    let gray: GrayImage = img.to_luma8();
    let total = gray.as_raw().len();
    if total == 0 {
        return Ok(BlankPageReport {
            source_path: src.to_string_lossy().into_owned(),
            is_blank: true,
            ink_ratio: 0.0,
            variance: 0.0,
            ink_threshold,
        });
    }

    let sum: u64 = gray.as_raw().iter().map(|&v| u64::from(v)).sum();
    let mean = sum as f64 / total as f64;
    let var_sum: f64 = gray
        .as_raw()
        .iter()
        .map(|&v| {
            let d = f64::from(v) - mean;
            d * d
        })
        .sum();
    let variance = var_sum / total as f64;

    let cutoff = (mean - 35.0).max(30.0);
    let dark_count = gray
        .as_raw()
        .iter()
        .filter(|&&v| f64::from(v) < cutoff)
        .count();
    let ink_ratio = dark_count as f64 / total as f64;
    let is_blank = ink_ratio < ink_threshold || variance < 15.0;

    Ok(BlankPageReport {
        source_path: src.to_string_lossy().into_owned(),
        is_blank,
        ink_ratio: (ink_ratio * 1_000_000.0).round() / 1_000_000.0,
        variance: (variance * 100.0).round() / 100.0,
        ink_threshold,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    #[test]
    fn blank_page_and_spread_split_work_on_synthetic_images() {
        let dir = std::env::temp_dir().join(format!("ocrcraft_img_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);

        // Blank white image
        let blank_p = dir.join("blank.png");
        let blank_img = GrayImage::from_pixel(120, 120, Luma([255]));
        assert!(blank_img.save(&blank_p).is_ok());
        let blank_rep = is_blank_page(&blank_p.to_string_lossy(), 0.005);
        assert!(blank_rep.is_ok());
        if let Ok(rep) = blank_rep {
            assert!(rep.is_blank);
        }

        // Spread image with dark spine at x=195..205
        let spread_p = dir.join("spread.png");
        let mut spread = RgbImage::from_pixel(400, 120, Rgb([240, 240, 240]));
        for x in 195..205 {
            for y in 0..120 {
                spread.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        assert!(spread.save(&spread_p).is_ok());
        let split_rep = split_facing_pages(&spread_p.to_string_lossy(), 0.2, 4);
        assert!(split_rep.is_ok());
        if let Ok(rep) = split_rep {
            assert!((190..=210).contains(&rep.split_x));
            assert!(Path::new(&rep.left_path).exists());
            assert!(Path::new(&rep.right_path).exists());
        }

        // Shadow cleanup
        let clean_rep = remove_gutter_shadow(&spread_p.to_string_lossy(), 9);
        assert!(clean_rep.is_ok());

        // Rotate 90
        let rot_rep = rotate_image(&spread_p.to_string_lossy(), 90);
        assert!(rot_rep.is_ok());
        if let Ok(rep) = rot_rep {
            assert_eq!(rep.width, 120);
            assert_eq!(rep.height, 400);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn write_test_png_300dpi(path: &Path, img: &RgbImage) -> Result<(), CoreError> {
        let mut raw = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut raw);
        use image::ImageEncoder as _;
        encoder
            .write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| CoreError::Processing(e.to_string()))?;
        // Inject pHYs chunk (11811 px/m = 300 DPI) right after IHDR (byte 33)
        let mut phys_data = Vec::with_capacity(9);
        phys_data.extend_from_slice(&11_811u32.to_be_bytes());
        phys_data.extend_from_slice(&11_811u32.to_be_bytes());
        phys_data.push(1u8);
        let mut chunk = Vec::with_capacity(21);
        chunk.extend_from_slice(&9u32.to_be_bytes());
        chunk.extend_from_slice(b"pHYs");
        chunk.extend_from_slice(&phys_data);
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in &chunk[4..] {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        chunk.extend_from_slice(&(!crc).to_be_bytes());
        let mut out = Vec::with_capacity(raw.len() + chunk.len());
        out.extend_from_slice(&raw[..33]);
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&raw[33..]);
        std::fs::write(path, out).map_err(|e| CoreError::Processing(e.to_string()))
    }

    #[test]
    fn edited_images_preserve_source_dpi_in_searchable_pdf() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_dpi_edit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);

        let src_p = dir.join("a4_300dpi.png");
        let mut img = RgbImage::from_pixel(300, 300, Rgb([245, 245, 245]));
        for x in 148..152 {
            for y in 0..300 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        write_test_png_300dpi(&src_p, &img)?;

        // 1. Rotate 90 -> still 300x300 @ 300 DPI -> PDF must be ~72x72 pt
        let rot = rotate_image(&src_p.to_string_lossy(), 90)?;
        let rot_pdf = crate::pdf::create_searchable_pdf(
            &rot.output_path,
            &dir.join("rot.pdf").to_string_lossy(),
            &[],
            "rot",
        )?;
        assert!(
            (rot_pdf.width_pt - 72.0).abs() < 1.5 && (rot_pdf.height_pt - 72.0).abs() < 1.5,
            "rotate lost DPI: got {}x{} pt",
            rot_pdf.width_pt,
            rot_pdf.height_pt
        );

        // 2. Shadow cleanup -> still 300x300 @ 300 DPI -> PDF must be ~72x72 pt
        let clean = remove_gutter_shadow(&src_p.to_string_lossy(), 6)?;
        let clean_pdf = crate::pdf::create_searchable_pdf(
            &clean.output_path,
            &dir.join("clean.pdf").to_string_lossy(),
            &[],
            "clean",
        )?;
        assert!(
            (clean_pdf.width_pt - 72.0).abs() < 1.5 && (clean_pdf.height_pt - 72.0).abs() < 1.5,
            "clean_shadow lost DPI: got {}x{} pt",
            clean_pdf.width_pt,
            clean_pdf.height_pt
        );

        // 3. Split spread -> height 300 @ 300 DPI -> PDF height must be ~72 pt
        let split = split_facing_pages(&src_p.to_string_lossy(), 0.2, 2)?;
        let left_pdf = crate::pdf::create_searchable_pdf(
            &split.left_path,
            &dir.join("left.pdf").to_string_lossy(),
            &[],
            "left",
        )?;
        assert!(
            (left_pdf.height_pt - 72.0).abs() < 1.5,
            "split_spread lost DPI: got height {} pt",
            left_pdf.height_pt
        );

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
