//! Shoebox receipt workflow: turn a pile of receipt scans/PDFs into one combined searchable PDF
//! plus an Excel ledger with date, shop, numeric amount, currency, and a link to each receipt's
//! page and amount location on the scan.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::batch::is_supported_extension;
use crate::document::read_document;
use crate::export::export_xlsx;
use crate::ocr_winrt::OcrWordBox;
use crate::organizer::classify_document;
use crate::paths::plain_path;
use crate::pdf::{create_multipage_searchable_pdf, SearchablePageInput};
use crate::roots::Roots;
use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShoeboxReceiptItem {
    pub source_file: String,
    pub pdf_page: usize,
    pub date: Option<String>,
    pub shop: String,
    pub amount_raw: Option<String>,
    pub amount_value: Option<f64>,
    pub currency: Option<String>,
    /// Link to the receipt page inside the combined PDF (e.g. `shoebox.pdf#page=2`).
    pub scan_link: String,
    /// Bounding box `[x, y, w, h]` in pixels of the matched amount token on the scan, if known.
    pub amount_bbox: Option<[f32; 4]>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShoeboxReport {
    pub title: String,
    pub output_dir: String,
    pub pdf_path: String,
    pub xlsx_path: String,
    pub receipt_count: usize,
    pub page_count: usize,
    pub total_by_currency: BTreeMap<String, f64>,
    pub items: Vec<ShoeboxReceiptItem>,
    pub warnings: Vec<String>,
}

fn allocate_target(dir: &Path, stem: &str, ext: &str, overwrite: bool) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if overwrite || !first.exists() {
        return first;
    }
    let mut n = 2u32;
    loop {
        let cand = dir.join(format!("{stem}_{n}.{ext}"));
        if !cand.exists() {
            return cand;
        }
        n = n.saturating_add(1);
    }
}

fn extract_shop_name(text: &str, fallback_stem: &str) -> String {
    for line in text.lines() {
        let t = line.trim();
        if t.len() < 2 || t.starts_with("--- Page") {
            continue;
        }
        let letters = t.chars().filter(|c| c.is_alphabetic()).count();
        if letters >= 2 {
            return t.chars().take(60).collect();
        }
    }
    fallback_stem.to_string()
}

fn split_currency_amount(raw: &str) -> (Option<String>, Option<f64>) {
    let mut parts = raw.split_whitespace();
    let Some(first) = parts.next() else {
        return (None, None);
    };
    let Some(second) = parts.next() else {
        return (None, None);
    };
    let currency = first.to_ascii_uppercase();
    let cleaned = if second.contains(',') && second.contains('.') {
        if second.rfind(',') > second.rfind('.') {
            second.replace('.', "").replace(',', ".")
        } else {
            second.replace(',', "")
        }
    } else if second.contains(',') {
        second.replace(',', ".")
    } else {
        second.to_string()
    };
    let value = cleaned.parse::<f64>().ok().filter(|v| v.is_finite());
    (Some(currency), value)
}

fn find_amount_bbox(words: &[OcrWordBox], amount_raw: Option<&str>) -> Option<[f32; 4]> {
    let raw = amount_raw?;
    let num_token = raw.split_whitespace().nth(1)?;
    let digits: String = num_token.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    words
        .iter()
        .find(|w| {
            let wd: String = w.text.chars().filter(|c| c.is_ascii_digit()).collect();
            !wd.is_empty() && (wd == digits || w.text.contains(num_token))
        })
        .map(|w| w.bbox)
}

fn collect_receipt_files(
    input_paths: &[String],
    roots: Option<&Roots>,
) -> Result<Vec<PathBuf>, CoreError> {
    let mut files = Vec::new();
    for raw in input_paths {
        let checked = plain_path(raw, "input_paths")?;
        let p = PathBuf::from(checked);
        if p.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(&p)
                .map_err(|e| CoreError::Processing(format!("failed reading folder {raw}: {e}")))?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|path| path.is_file() && is_supported_extension(path))
                .collect();
            entries.sort();
            for entry in entries {
                if let Some(r) = roots {
                    let s = entry.to_string_lossy();
                    files.push(PathBuf::from(r.may_read(&s)?));
                } else {
                    files.push(entry);
                }
            }
        } else if p.is_file() {
            files.push(p);
        } else {
            return Err(CoreError::NotFound(format!("receipt not found: {raw}")));
        }
    }
    if files.is_empty() {
        return Err(CoreError::InvalidParameter(
            "no receipt images or PDFs found in input_paths".to_string(),
        ));
    }
    Ok(files)
}

pub fn process_shoebox(
    input_paths: &[String],
    output_dir: &str,
    engine: &str,
    language: Option<&str>,
    title: Option<&str>,
    overwrite: bool,
    roots: Option<&Roots>,
) -> Result<ShoeboxReport, CoreError> {
    if input_paths.is_empty() {
        return Err(CoreError::InvalidParameter(
            "input_paths must contain at least one receipt file or folder".to_string(),
        ));
    }
    let out_dir_str = plain_path(output_dir, "output_dir")?;
    let out_dir = PathBuf::from(out_dir_str);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| CoreError::Processing(format!("failed creating shoebox dir: {e}")))?;

    let files = collect_receipt_files(input_paths, roots)?;
    let box_title = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Receipt Shoebox")
        .to_string();

    let pdf_path = allocate_target(&out_dir, "shoebox", "pdf", overwrite);
    let xlsx_path = allocate_target(&out_dir, "shoebox", "xlsx", overwrite);
    let pdf_name = pdf_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("shoebox.pdf")
        .to_string();

    let mut docs = Vec::with_capacity(files.len());
    let mut all_pages: Vec<SearchablePageInput> = Vec::new();
    let mut items: Vec<ShoeboxReceiptItem> = Vec::with_capacity(files.len());
    let mut total_by_currency: BTreeMap<String, f64> = BTreeMap::new();
    let mut warnings: Vec<String> = Vec::new();

    for file in &files {
        let src_str = file.to_string_lossy().into_owned();
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("receipt");
        let doc = read_document(file, engine, language)?;
        let start_page = all_pages.len() + 1;
        let text = doc.text();
        let first_words = doc
            .pages
            .first()
            .map(|p| p.words.as_slice())
            .unwrap_or_default();
        let cls = classify_document(stem, &text);
        let shop = extract_shop_name(&text, stem);
        let (currency, amount_value) = cls
            .detected_amount
            .as_deref()
            .map(split_currency_amount)
            .unwrap_or((None, None));
        if let (Some(cur), Some(val)) = (&currency, amount_value) {
            let entry = total_by_currency.entry(cur.clone()).or_insert(0.0);
            *entry = ((*entry + val) * 100.0).round() / 100.0;
        }
        let amount_bbox = find_amount_bbox(first_words, cls.detected_amount.as_deref());
        let scan_link = format!("{pdf_name}#page={start_page}");

        all_pages.extend(doc.pdf_pages());
        warnings.extend(doc.warnings.clone());
        items.push(ShoeboxReceiptItem {
            source_file: src_str,
            pdf_page: start_page,
            date: cls.detected_date,
            shop,
            amount_raw: cls.detected_amount,
            amount_value,
            currency,
            scan_link,
            amount_bbox,
            warnings: doc.warnings.clone(),
        });
        docs.push(doc);
    }

    let pdf_rep = create_multipage_searchable_pdf(&all_pages, &pdf_path.to_string_lossy())?;
    drop(docs);

    let mut md = String::from(
        "| Page | Date | Shop | Amount | Currency | Source File | Scan Link | BBox |\n|---|---|---|---|---|---|---|---|\n",
    );
    for item in &items {
        let date = item.date.as_deref().unwrap_or("");
        let amt = item
            .amount_value
            .map(|v| format!("{v:.2}"))
            .unwrap_or_default();
        let cur = item.currency.as_deref().unwrap_or("");
        let bbox = item
            .amount_bbox
            .map(|[x, y, w, h]| format!("{x:.0},{y:.0},{w:.0}x{h:.0}"))
            .unwrap_or_default();
        let shop = item.shop.replace('|', "/");
        let src_name = Path::new(&item.source_file)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&item.source_file)
            .replace('|', "/");
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            item.pdf_page, date, shop, amt, cur, src_name, item.scan_link, bbox
        ));
    }
    let _ = export_xlsx(&md, &xlsx_path.to_string_lossy())?;

    Ok(ShoeboxReport {
        title: box_title,
        output_dir: out_dir.to_string_lossy().into_owned(),
        pdf_path: pdf_rep.output_path,
        xlsx_path: xlsx_path.to_string_lossy().into_owned(),
        receipt_count: items.len(),
        page_count: pdf_rep.page_count,
        total_by_currency,
        items,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shoebox_builds_combined_pdf_and_xlsx_ledger() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_shoebox_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let in_dir = dir.join("receipts");
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&in_dir).map_err(|e| CoreError::Processing(e.to_string()))?;

        for name in ["r1.png", "r2.png"] {
            image::RgbImage::from_pixel(120, 160, image::Rgb([255, 255, 255]))
                .save(in_dir.join(name))
                .map_err(|e| CoreError::Processing(e.to_string()))?;
        }

        let rep = process_shoebox(
            &[in_dir.to_string_lossy().into_owned()],
            &out_dir.to_string_lossy(),
            "demo",
            None,
            Some("Q1 Receipts"),
            true,
            None,
        )?;
        assert_eq!(rep.receipt_count, 2);
        assert_eq!(rep.page_count, 2);
        assert!(Path::new(&rep.pdf_path).is_file());
        assert!(Path::new(&rep.xlsx_path).is_file());
        assert_eq!(rep.items[0].scan_link, "shoebox.pdf#page=1");
        assert_eq!(rep.items[1].scan_link, "shoebox.pdf#page=2");

        let insp = crate::pdf::inspect_pdf(&rep.pdf_path)?;
        assert_eq!(insp.page_count, 2);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn split_currency_amount_handles_european_and_us_formats() {
        assert_eq!(
            split_currency_amount("EUR 12,50"),
            (Some("EUR".into()), Some(12.5))
        );
        assert_eq!(
            split_currency_amount("EUR 1.234,56"),
            (Some("EUR".into()), Some(1234.56))
        );
        assert_eq!(
            split_currency_amount("USD 1,234.56"),
            (Some("USD".into()), Some(1234.56))
        );
    }
}
