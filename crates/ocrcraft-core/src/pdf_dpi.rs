use crate::CoreError;

pub(crate) fn read_image_dpi(raw: &[u8]) -> Option<(f32, f32)> {
    // PNG signature + pHYs chunk (pixels per meter when unit == 1).
    if raw.len() >= 8 && &raw[..8] == b"\x89PNG\r\n\x1a\n" {
        let mut pos = 8usize;
        while pos + 12 <= raw.len() {
            let chunk_len =
                u32::from_be_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
            let chunk_type = &raw[pos + 4..pos + 8];
            let data_start = pos + 8;
            let data_end = data_start.saturating_add(chunk_len);
            if data_end + 4 > raw.len() {
                break;
            }
            if chunk_type == b"pHYs" && chunk_len == 9 {
                let ppux = u32::from_be_bytes([
                    raw[data_start],
                    raw[data_start + 1],
                    raw[data_start + 2],
                    raw[data_start + 3],
                ]);
                let ppuy = u32::from_be_bytes([
                    raw[data_start + 4],
                    raw[data_start + 5],
                    raw[data_start + 6],
                    raw[data_start + 7],
                ]);
                let unit = raw[data_start + 8];
                if unit == 1 && ppux > 0 && ppuy > 0 {
                    let dpi_x = ppux as f32 * 0.0254;
                    let dpi_y = ppuy as f32 * 0.0254;
                    if (10.0..=2400.0).contains(&dpi_x) && (10.0..=2400.0).contains(&dpi_y) {
                        return Some((dpi_x, dpi_y));
                    }
                }
                break;
            }
            if chunk_type == b"IEND" {
                break;
            }
            pos = data_end + 4;
        }
        return None;
    }

    // JPEG SOI + JFIF APP0 density header.
    if raw.len() >= 4 && raw[0] == 0xFF && raw[1] == 0xD8 {
        let mut pos = 2usize;
        while pos + 4 <= raw.len() {
            if raw[pos] != 0xFF {
                break;
            }
            while pos < raw.len() && raw[pos] == 0xFF {
                pos += 1;
            }
            if pos >= raw.len() {
                break;
            }
            let marker = raw[pos];
            pos += 1;
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if pos + 2 > raw.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([raw[pos], raw[pos + 1]]) as usize;
            if seg_len < 2 || pos + seg_len > raw.len() {
                break;
            }
            let seg = &raw[pos + 2..pos + seg_len];
            if marker == 0xE0 && seg.len() >= 12 && &seg[..5] == b"JFIF\0" {
                let units = seg[7];
                let x_den = u16::from_be_bytes([seg[8], seg[9]]);
                let y_den = u16::from_be_bytes([seg[10], seg[11]]);
                if x_den > 0 && y_den > 0 {
                    let dpi = match units {
                        1 => Some((f32::from(x_den), f32::from(y_den))),
                        2 => Some((f32::from(x_den) * 2.54, f32::from(y_den) * 2.54)),
                        _ => None,
                    };
                    if let Some((dx, dy)) = dpi {
                        if (10.0..=2400.0).contains(&dx) && (10.0..=2400.0).contains(&dy) {
                            return Some((dx, dy));
                        }
                    }
                }
                break;
            }
            pos += seg_len;
        }
    }

    // TIFF header (II 42 = little-endian, MM 42 = big-endian) IFD0 tags 282/283/296.
    if raw.len() >= 8 {
        let is_le = &raw[..4] == b"II\x2A\x00";
        let is_be = &raw[..4] == b"MM\x00\x2A";
        if is_le || is_be {
            let r_u16 = |off: usize| -> Option<u16> {
                let b = raw.get(off..off + 2)?;
                Some(if is_le {
                    u16::from_le_bytes([b[0], b[1]])
                } else {
                    u16::from_be_bytes([b[0], b[1]])
                })
            };
            let r_u32 = |off: usize| -> Option<u32> {
                let b = raw.get(off..off + 4)?;
                Some(if is_le {
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                } else {
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
                })
            };
            let r_rat = |off: usize| -> Option<f32> {
                let num = r_u32(off)?;
                let den = r_u32(off + 4)?;
                if den == 0 {
                    None
                } else {
                    Some(num as f32 / den as f32)
                }
            };
            if let Some(ifd_off) = r_u32(4).map(|v| v as usize) {
                if let Some(count) = r_u16(ifd_off).map(usize::from) {
                    let mut x_res: Option<f32> = None;
                    let mut y_res: Option<f32> = None;
                    let mut unit: u16 = 2; // TIFF default: inch
                    for i in 0..count {
                        let e_off = ifd_off + 2 + i * 12;
                        let Some(tag) = r_u16(e_off) else { break };
                        let Some(typ) = r_u16(e_off + 2) else { break };
                        match tag {
                            282 if typ == 5 => {
                                if let Some(val_off) = r_u32(e_off + 8) {
                                    x_res = r_rat(val_off as usize);
                                }
                            }
                            283 if typ == 5 => {
                                if let Some(val_off) = r_u32(e_off + 8) {
                                    y_res = r_rat(val_off as usize);
                                }
                            }
                            296 if typ == 3 => {
                                if let Some(u) = r_u16(e_off + 8) {
                                    unit = u;
                                }
                            }
                            _ => {}
                        }
                    }
                    if let (Some(xr), Some(yr)) = (x_res, y_res) {
                        let mult = match unit {
                            2 => 1.0_f32,
                            3 => 2.54_f32,
                            _ => 0.0_f32,
                        };
                        let dx = xr * mult;
                        let dy = yr * mult;
                        if (10.0..=2400.0).contains(&dx) && (10.0..=2400.0).contains(&dy) {
                            return Some((dx, dy));
                        }
                    }
                }
            }
        }
    }

    None
}

pub(crate) fn read_file_dpi(path: &std::path::Path) -> Option<(f32, f32)> {
    let raw = std::fs::read(path).ok()?;
    read_image_dpi(&raw)
}

fn png_crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub(crate) fn save_png_preserving_dpi(
    img: &image::DynamicImage,
    out_path: &std::path::Path,
    dpi: Option<(f32, f32)>,
) -> Result<(), CoreError> {
    let rgba = img.to_rgba8();
    let mut raw = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut raw);
    use image::ImageEncoder as _;
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| CoreError::Processing(format!("png encode failed: {e}")))?;

    if let Some((dx, dy)) = dpi {
        if (10.0..=2400.0).contains(&dx)
            && (10.0..=2400.0).contains(&dy)
            && raw.len() > 33
            && &raw[..8] == b"\x89PNG\r\n\x1a\n"
        {
            let ppux = (dx / 0.0254).round().clamp(1.0, u32::MAX as f32) as u32;
            let ppuy = (dy / 0.0254).round().clamp(1.0, u32::MAX as f32) as u32;
            let mut chunk = Vec::with_capacity(21);
            chunk.extend_from_slice(&9u32.to_be_bytes());
            chunk.extend_from_slice(b"pHYs");
            chunk.extend_from_slice(&ppux.to_be_bytes());
            chunk.extend_from_slice(&ppuy.to_be_bytes());
            chunk.push(1u8); // unit = meters
            let crc = png_crc32(&chunk[4..]);
            chunk.extend_from_slice(&crc.to_be_bytes());

            let mut with_phys = Vec::with_capacity(raw.len() + chunk.len());
            with_phys.extend_from_slice(&raw[..33]);
            with_phys.extend_from_slice(&chunk);
            with_phys.extend_from_slice(&raw[33..]);
            raw = with_phys;
        }
    }

    std::fs::write(out_path, raw)
        .map_err(|e| CoreError::Processing(format!("failed saving png: {e}")))
}
