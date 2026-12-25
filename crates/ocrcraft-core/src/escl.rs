use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EsclCapabilities {
    pub base_url: String,
    pub make_and_model: String,
    pub serial_number: Option<String>,
    pub has_platen: bool,
    pub has_adf: bool,
    pub supported_formats: Vec<String>,
    pub supported_dpis: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EsclCaptureReport {
    pub base_url: String,
    pub source: String,
    pub requested_dpi: u32,
    pub actual_dpi: Option<u32>,
    pub color_mode: String,
    pub duplex: bool,
    pub output_path: String,
    pub files: Vec<String>,
    pub size_bytes: usize,
    pub warnings: Vec<String>,
}

fn validate_escl_base_url(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(CoreError::InvalidParameter(
            "base_url must start with http:// or https:// (e.g. http://192.168.1.50:8080)"
                .to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn extract_xml_tag_text(xml: &str, local_name: &str) -> Option<String> {
    let open_plain = format!("<{local_name}>");
    let open_ns = format!(":{local_name}>");
    let close_plain = format!("</{local_name}>");
    let close_ns = format!(":{local_name}>");

    let start_pos = xml
        .find(&open_plain)
        .map(|i| i + open_plain.len())
        .or_else(|| xml.find(&open_ns).map(|i| i + open_ns.len()))?;
    let rest = &xml[start_pos..];
    let end_rel = rest.find(&close_plain).or_else(|| {
        rest.find("</").and_then(|c| {
            let tail = &rest[c..];
            tail.find(&close_ns).map(|_| c)
        })
    })?;
    let val = rest[..end_rel].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn extract_all_xml_tag_texts(xml: &str, local_name: &str) -> Vec<String> {
    let mut results = Vec::new();
    let needle = format!("{local_name}>");
    let mut cursor = 0usize;
    while let Some(rel) = xml[cursor..].find(&needle) {
        let abs = cursor + rel;
        let is_tag_start =
            abs > 0 && (xml.as_bytes()[abs - 1] == b'<' || xml.as_bytes()[abs - 1] == b':');
        let is_closing = xml[..abs]
            .rfind('<')
            .is_some_and(|lt| xml.as_bytes().get(lt + 1) == Some(&b'/'));
        let content_start = abs + needle.len();
        if !is_closing && is_tag_start {
            if let Some(close_rel) = xml[content_start..].find("</") {
                let val = xml[content_start..content_start + close_rel].trim();
                if !val.is_empty() && !results.iter().any(|x| x == val) {
                    results.push(val.to_string());
                }
                cursor = content_start + close_rel + 2;
                continue;
            }
        }
        cursor = content_start;
    }
    results
}

pub fn parse_escl_capabilities(base_url: &str, xml: &str) -> EsclCapabilities {
    let make_and_model = extract_xml_tag_text(xml, "MakeAndModel")
        .unwrap_or_else(|| "Unknown eSCL Scanner".to_string());
    let serial_number = extract_xml_tag_text(xml, "SerialNumber");
    let has_platen = xml.contains("Platen");
    let has_adf = xml.contains("Adf");
    let supported_formats = extract_all_xml_tag_texts(xml, "DocumentFormat");
    let mut supported_dpis: Vec<u32> = extract_all_xml_tag_texts(xml, "XResolution")
        .into_iter()
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    supported_dpis.sort_unstable();
    supported_dpis.dedup();

    EsclCapabilities {
        base_url: base_url.to_string(),
        make_and_model,
        serial_number,
        has_platen,
        has_adf,
        supported_formats,
        supported_dpis,
    }
}

pub fn build_escl_scan_settings_xml(
    source: &str,
    dpi: u32,
    color_mode: &str,
    mime: &str,
    duplex: bool,
) -> String {
    let input_source = match source.trim().to_ascii_lowercase().as_str() {
        "feeder" | "adf" => "Feeder",
        _ => "Platen",
    };
    let escl_color = match color_mode.trim().to_ascii_lowercase().as_str() {
        "grayscale" | "gray" | "bw" | "negative_bw" => "Grayscale8",
        _ => "RGB24",
    };
    let clamped_dpi = dpi.clamp(75, 4800);
    let duplex_tag = if duplex {
        "\n  <scan:Duplex>true</scan:Duplex>"
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<scan:ScanSettings xmlns:scan="http://schemas.hp.com/imaging/escl/2011/05/03" xmlns:pwg="http://www.pwg.org/schemas/2010/12/sm">
  <pwg:Version>2.0</pwg:Version>
  <scan:Intent>Document</scan:Intent>
  <pwg:InputSource>{input_source}</pwg:InputSource>{duplex_tag}
  <scan:ColorMode>{escl_color}</scan:ColorMode>
  <scan:XResolution>{clamped_dpi}</scan:XResolution>
  <scan:YResolution>{clamped_dpi}</scan:YResolution>
  <pwg:DocumentFormat>{mime}</pwg:DocumentFormat>
</scan:ScanSettings>"#
    )
}

/// Query an AirScan / eSCL network scanner's capabilities over HTTP/HTTPS.
pub fn fetch_escl_capabilities(base_url: &str) -> Result<EsclCapabilities, CoreError> {
    let clean = validate_escl_base_url(base_url)?;
    let url = format!("{clean}/eSCL/ScannerCapabilities");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let resp = agent
        .get(&url)
        .call()
        .map_err(|e| CoreError::Processing(format!("eSCL capabilities GET failed: {e}")))?;
    let xml = resp
        .into_string()
        .map_err(|e| CoreError::Processing(format!("eSCL capabilities body read failed: {e}")))?;
    Ok(parse_escl_capabilities(&clean, &xml))
}

fn allocate_unique_escl_file(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut counter: u32 = 1;
    loop {
        let name = if counter == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}_{counter}.{ext}")
        };
        let cand = dir.join(name);
        if !cand.exists() {
            return cand;
        }
        counter = counter.saturating_add(1);
    }
}

/// Trigger a scan job on an AirScan / eSCL network scanner and download all scanned pages
/// (looping `/NextDocument` until HTTP 404 for multi-page ADF and duplex stacks).
pub fn capture_escl_scan(
    base_url: &str,
    source: &str,
    dpi: u32,
    color_mode: &str,
    output_dir: Option<&str>,
    duplex: bool,
) -> Result<EsclCaptureReport, CoreError> {
    let clean = validate_escl_base_url(base_url)?;
    let src_norm = source.trim().to_ascii_lowercase();
    let is_feeder = matches!(src_norm.as_str(), "feeder" | "adf");
    if duplex && !is_feeder {
        return Err(CoreError::InvalidParameter(
            "eSCL duplex scanning requires source='feeder' (flatbed/platen cannot scan duplex)"
                .to_string(),
        ));
    }
    let dest_dir = match output_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw.contains("..") {
                return Err(CoreError::InvalidParameter(
                    "output_dir must not contain '..'".to_string(),
                ));
            }
            PathBuf::from(raw)
        }
        None => {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            base.join("ocrcraft").join("scans")
        }
    };
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| CoreError::Processing(format!("failed creating scan dir: {e}")))?;

    let mime = "image/jpeg";
    let settings_xml = build_escl_scan_settings_xml(source, dpi, color_mode, mime, duplex);
    let jobs_url = format!("{clean}/eSCL/ScanJobs");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .build();

    let post_resp = agent
        .post(&jobs_url)
        .set("Content-Type", "text/xml")
        .send_string(&settings_xml)
        .map_err(|e| CoreError::Processing(format!("eSCL ScanJobs POST failed: {e}")))?;

    let location = post_resp
        .header("Location")
        .ok_or_else(|| {
            CoreError::Processing("eSCL ScanJobs response missing Location header".to_string())
        })?
        .trim()
        .to_string();

    let doc_url = if location.starts_with("http://") || location.starts_with("https://") {
        format!("{}/NextDocument", location.trim_end_matches('/'))
    } else {
        format!("{}/{}/NextDocument", clean, location.trim_matches('/'))
    };

    let stamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    let mut warnings = Vec::new();
    let max_pages = if is_feeder { 200usize } else { 1usize };

    for page_num in 1..=max_pages {
        let mut attempt = 0u32;
        let call_res = loop {
            match agent.get(&doc_url).call() {
                Err(ureq::Error::Status(503, _)) if attempt < 5 => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(150 * u64::from(attempt)));
                    continue;
                }
                other => break other,
            }
        };
        match call_res {
            Ok(doc_resp) => {
                let content_type = doc_resp.content_type().to_ascii_lowercase();
                let ext = if content_type.contains("png") {
                    "png"
                } else if content_type.contains("pdf") {
                    "pdf"
                } else {
                    "jpg"
                };

                let mut bytes = Vec::new();
                use std::io::Read as _;
                doc_resp
                    .into_reader()
                    .take(100 * 1024 * 1024)
                    .read_to_end(&mut bytes)
                    .map_err(|e| {
                        CoreError::Processing(format!("eSCL document read failed: {e}"))
                    })?;

                if bytes.is_empty() {
                    if files.is_empty() {
                        return Err(CoreError::Processing(
                            "eSCL scanner returned an empty document".to_string(),
                        ));
                    }
                    break;
                }

                total_bytes += bytes.len();
                let stem = format!("escl_{stamp}_p{page_num:03}");
                let out_path = allocate_unique_escl_file(&dest_dir, &stem, ext);
                std::fs::write(&out_path, &bytes)
                    .map_err(|e| CoreError::Processing(format!("failed writing eSCL scan: {e}")))?;

                let mut final_path = out_path.to_string_lossy().into_owned();
                let mode_low = color_mode.trim().to_ascii_lowercase();
                if mode_low == "negative_color" {
                    match crate::photo::invert_negative(&final_path, "c41", 1.0) {
                        Ok(inv) => final_path = inv.output_path,
                        Err(err) => warnings.push(format!("C-41 negative inversion failed: {err}")),
                    }
                } else if mode_low == "negative_bw" {
                    match crate::photo::invert_negative(&final_path, "bw", 1.0) {
                        Ok(inv) => final_path = inv.output_path,
                        Err(err) => warnings.push(format!("B&W negative inversion failed: {err}")),
                    }
                }
                files.push(final_path);
            }
            Err(ureq::Error::Status(404, _)) if !files.is_empty() => {
                // Standard eSCL end-of-stack signal for ADF/duplex jobs
                break;
            }
            Err(err) => {
                if files.is_empty() {
                    return Err(CoreError::Processing(format!(
                        "eSCL NextDocument GET failed: {err}"
                    )));
                }
                warnings.push(format!("eSCL stopped after {} page(s): {err}", files.len()));
                break;
            }
        }
    }

    let first_path = files.first().cloned().unwrap_or_default();
    let requested_dpi = dpi.clamp(75, 4800);
    let actual_dpi = if first_path.is_empty() {
        None
    } else {
        crate::pdf::read_file_dpi(Path::new(&first_path))
            .map(|(dx, dy)| dx.max(dy).round() as u32)
    };
    if let Some(act) = actual_dpi {
        if act != requested_dpi {
            warnings.push(format!(
                "requested {requested_dpi} DPI, scanner image reports {act} DPI"
            ));
        }
    }
    Ok(EsclCaptureReport {
        base_url: clean,
        source: source.to_string(),
        requested_dpi,
        actual_dpi,
        color_mode: color_mode.to_string(),
        duplex,
        output_path: first_path,
        files,
        size_bytes: total_bytes,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn parse_escl_capabilities_extracts_model_sources_and_dpis() {
        let sample_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<scan:ScannerCapabilities xmlns:scan="http://schemas.hp.com/imaging/escl/2011/05/03" xmlns:pwg="http://www.pwg.org/schemas/2010/12/sm">
  <pwg:MakeAndModel>Canon LiDE 400 AirScan</pwg:MakeAndModel>
  <pwg:SerialNumber>SN-12345</pwg:SerialNumber>
  <scan:Platen>
    <scan:PlatenInputCaps>
      <scan:DocumentFormats>
        <pwg:DocumentFormat>image/jpeg</pwg:DocumentFormat>
        <pwg:DocumentFormat>image/png</pwg:DocumentFormat>
      </scan:DocumentFormats>
      <scan:DiscreteResolutions>
        <scan:DiscreteResolution><scan:XResolution>300</scan:XResolution></scan:DiscreteResolution>
        <scan:DiscreteResolution><scan:XResolution>600</scan:XResolution></scan:DiscreteResolution>
      </scan:DiscreteResolutions>
    </scan:PlatenInputCaps>
  </scan:Platen>
</scan:ScannerCapabilities>"#;
        let caps = parse_escl_capabilities("http://127.0.0.1:8080", sample_xml);
        assert_eq!(caps.make_and_model, "Canon LiDE 400 AirScan");
        assert_eq!(caps.serial_number.as_deref(), Some("SN-12345"));
        assert!(caps.has_platen);
        assert!(!caps.has_adf);
        assert_eq!(caps.supported_dpis, vec![300, 600]);
        assert!(caps.supported_formats.iter().any(|f| f == "image/png"));
    }

    #[test]
    fn escl_capabilities_and_capture_work_against_local_mock_scanner() -> Result<(), CoreError> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| CoreError::Processing(format!("bind failed: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| CoreError::Processing(format!("local_addr failed: {e}")))?;
        let base_url = format!("http://{addr}");

        let server = std::thread::spawn(move || {
            let mut next_doc_calls = 0usize;
            for _ in 0..5 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut raw = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0usize;
                    loop {
                        let n = stream.read(&mut chunk).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&chunk[..n]);
                        if header_end.is_none() {
                            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                header_end = Some(pos + 4);
                                let hdr_str = String::from_utf8_lossy(&raw[..pos]);
                                for line in hdr_str.lines() {
                                    if let Some((k, v)) = line.split_once(':') {
                                        if k.trim().eq_ignore_ascii_case("content-length") {
                                            content_len = v.trim().parse().unwrap_or(0);
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(end) = header_end {
                            if raw.len() >= end + content_len {
                                break;
                            }
                        }
                    }
                    let req = String::from_utf8_lossy(&raw);
                    if req.starts_with("GET /eSCL/ScannerCapabilities") {
                        let body = "<ScannerCapabilities><MakeAndModel>Mock AirScan</MakeAndModel><Platen><XResolution>300</XResolution></Platen><Adf/></ScannerCapabilities>";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    } else if req.starts_with("POST /eSCL/ScanJobs") {
                        let resp = "HTTP/1.1 201 Created\r\nLocation: /eSCL/ScanJobs/42\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(resp.as_bytes());
                    } else if req.starts_with("GET /eSCL/ScanJobs/42/NextDocument") {
                        next_doc_calls += 1;
                        if next_doc_calls <= 2 {
                            let body = b"\xFF\xD8\xFF\xE0FAKEJPEGDATA\xFF\xD9";
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(body);
                        } else {
                            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                            let _ = stream.write_all(resp.as_bytes());
                        }
                    }
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
        });

        let caps = fetch_escl_capabilities(&base_url)?;
        assert_eq!(caps.make_and_model, "Mock AirScan");
        assert!(caps.has_platen);
        assert!(caps.has_adf);

        let dir = std::env::temp_dir().join(format!("ocrcraft_escl_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rep = capture_escl_scan(
            &base_url,
            "feeder",
            300,
            "color",
            Some(&dir.to_string_lossy()),
            true,
        )?;
        assert_eq!(rep.files.len(), 2);
        assert!(rep.duplex);
        assert!(Path::new(&rep.files[0]).is_file());
        assert!(Path::new(&rep.files[1]).is_file());
        assert!(rep.size_bytes > 20);

        let _ = server.join();
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn escl_rejects_duplex_on_flatbed_and_retries_503_and_reads_actual_dpi() -> Result<(), CoreError>
    {
        // B3: duplex on flatbed must be rejected
        let err = capture_escl_scan("http://127.0.0.1:9", "flatbed", 300, "color", None, true);
        assert!(matches!(err, Err(CoreError::InvalidParameter(_))));

        // B2 + B4: 503 busy retry succeeds and actual DPI is read from returned PNG
        let dir = std::env::temp_dir().join(format!("ocrcraft_escl_b2b4_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Processing(format!("mkdir: {e}")))?;
        let seed_png = dir.join("seed_600.png");
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            16,
            16,
            image::Rgb([200, 200, 200]),
        ));
        crate::pdf::save_png_preserving_dpi(&img, &seed_png, Some((600.0, 600.0)))?;
        let png_bytes = std::fs::read(&seed_png)
            .map_err(|e| CoreError::Processing(format!("read seed: {e}")))?;

        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| CoreError::Processing(format!("bind failed: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| CoreError::Processing(format!("local_addr: {e}")))?;
        let base_url = format!("http://{addr}");

        let server = std::thread::spawn(move || {
            let mut next_calls = 0usize;
            for _ in 0..3 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut raw = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0usize;
                    loop {
                        let n = stream.read(&mut chunk).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&chunk[..n]);
                        if header_end.is_none() {
                            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                header_end = Some(pos + 4);
                                let hdr_str = String::from_utf8_lossy(&raw[..pos]);
                                for line in hdr_str.lines() {
                                    if let Some((k, v)) = line.split_once(':') {
                                        if k.trim().eq_ignore_ascii_case("content-length") {
                                            content_len = v.trim().parse().unwrap_or(0);
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(end) = header_end {
                            if raw.len() >= end + content_len {
                                break;
                            }
                        }
                    }
                    let req = String::from_utf8_lossy(&raw);
                    if req.starts_with("POST /eSCL/ScanJobs") {
                        let resp = "HTTP/1.1 201 Created\r\nLocation: /eSCL/ScanJobs/99\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(resp.as_bytes());
                    } else if req.starts_with("GET /eSCL/ScanJobs/99/NextDocument") {
                        next_calls += 1;
                        if next_calls == 1 {
                            let resp = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                            let _ = stream.write_all(resp.as_bytes());
                        } else {
                            let hdr = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                png_bytes.len()
                            );
                            let _ = stream.write_all(hdr.as_bytes());
                            let _ = stream.write_all(&png_bytes);
                        }
                    }
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
        });

        let out_dir = dir.join("out");
        let rep = capture_escl_scan(
            &base_url,
            "flatbed",
            300,
            "color",
            Some(&out_dir.to_string_lossy()),
            false,
        )?;
        assert_eq!(rep.requested_dpi, 300);
        assert_eq!(rep.actual_dpi, Some(600));
        assert!(rep.warnings.iter().any(|w| w.contains("600 DPI")));

        let _ = server.join();
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
