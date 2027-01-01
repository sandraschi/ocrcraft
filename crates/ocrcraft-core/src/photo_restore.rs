use std::path::Path;

use image::{GenericImageView, Rgb, RgbImage};

use crate::photo::{
    allocate_unique_output, check_single_photo, percentile_from_hist, PhotoProcessReport,
};
use crate::CoreError;

/// Infrared dust & scratch removal for dye-based C-41 and E-6 films.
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
