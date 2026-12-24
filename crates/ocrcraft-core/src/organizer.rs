use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassificationReport {
    pub category: String,
    pub detected_date: Option<String>,
    pub detected_amount: Option<String>,
    pub suggested_tags: Vec<String>,
    pub suggested_slug: String,
    pub suggested_filename: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileOrganizeReport {
    pub category: String,
    pub destination_dir: String,
    pub copied_source: Option<String>,
    pub markdown_path: String,
    pub classification: ClassificationReport,
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "document".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

fn detect_date(text: &str) -> Option<String> {
    // Scan tokens for YYYY-MM-DD or DD.MM.YYYY
    for raw_tok in text.split_whitespace() {
        let tok = raw_tok.trim_matches(|c: char| !c.is_ascii_digit() && c != '-' && c != '.');
        let bytes = tok.as_bytes();
        if bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes[0..4].iter().all(u8::is_ascii_digit)
            && bytes[5..7].iter().all(u8::is_ascii_digit)
            && bytes[8..10].iter().all(u8::is_ascii_digit)
        {
            return Some(tok.to_string());
        }
        if bytes.len() == 10
            && bytes[2] == b'.'
            && bytes[5] == b'.'
            && bytes[0..2].iter().all(u8::is_ascii_digit)
            && bytes[3..5].iter().all(u8::is_ascii_digit)
            && bytes[6..10].iter().all(u8::is_ascii_digit)
        {
            let yyyy = &tok[6..10];
            let mm = &tok[3..5];
            let dd = &tok[0..2];
            return Some(format!("{yyyy}-{mm}-{dd}"));
        }
    }
    None
}

fn detect_amount(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    for (i, &tok) in tokens.iter().enumerate() {
        let upper = tok.to_ascii_uppercase();
        if upper == "EUR" || upper == "USD" || upper == "CHF" {
            if let Some(&next) = tokens.get(i + 1) {
                let num = next.trim_matches(|c: char| !c.is_ascii_digit() && c != '.' && c != ',');
                if !num.is_empty() && num.chars().any(|c| c.is_ascii_digit()) {
                    return Some(format!("{upper} {num}"));
                }
            }
        }
        if let Some(rest) = tok.strip_prefix('$') {
            let num = rest.trim_matches(|c: char| !c.is_ascii_digit() && c != '.' && c != ',');
            if !num.is_empty() && num.chars().any(|c| c.is_ascii_digit()) {
                return Some(format!("USD {num}"));
            }
        }
    }
    None
}

pub fn classify_document(title: &str, text: &str) -> ClassificationReport {
    let combined = format!("{title}\n{text}").to_ascii_lowercase();

    let rules: &[(&str, &[&str])] = &[
        (
            "tax",
            &["finanzamt", "tax", "steuer", "vat", "ust-id", "w-2", "1099"],
        ),
        (
            "invoice",
            &[
                "invoice",
                "rechnung",
                "iban",
                "amount due",
                "billing",
                "zahlbar",
            ],
        ),
        (
            "receipt",
            &[
                "receipt",
                "kassenbon",
                "beleg",
                "subtotal",
                "cashier",
                "mwst",
            ],
        ),
        (
            "contract",
            &[
                "agreement",
                "contract",
                "vertrag",
                "hereinafter",
                "signature",
                "party",
            ],
        ),
        (
            "book_page",
            &["chapter", "kapitel", "table of contents", "isbn"],
        ),
        (
            "form",
            &[
                "application form",
                "antrag",
                "checkbox",
                "signature of applicant",
            ],
        ),
        (
            "letter",
            &["dear ", "sehr geehrte", "sincerely", "mit freundlichen"],
        ),
    ];

    let mut category = "general".to_string();
    let mut tags = Vec::new();

    for &(cat, keywords) in rules {
        if keywords.iter().any(|kw| combined.contains(kw)) {
            if category == "general" {
                category = cat.to_string();
            }
            if !tags.iter().any(|t| t == cat) {
                tags.push(cat.to_string());
            }
        }
    }
    if tags.is_empty() {
        tags.push("general".to_string());
    }

    let detected_date = detect_date(text);
    let detected_amount = detect_amount(text);
    let date_prefix = detected_date
        .clone()
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());
    let base_slug = slugify(title);
    let suggested_slug = format!("ocr/{category}/{date_prefix}-{base_slug}");
    let suggested_filename = format!("{date_prefix}_{category}_{base_slug}.md");

    ClassificationReport {
        category,
        detected_date,
        detected_amount,
        suggested_tags: tags,
        suggested_slug,
        suggested_filename,
    }
}

pub fn organize_and_file(
    title: &str,
    text: &str,
    source_path: Option<&str>,
    archive_root: Option<&str>,
) -> Result<FileOrganizeReport, CoreError> {
    let classification = classify_document(title, text);
    let year = classification
        .detected_date
        .as_deref()
        .and_then(|d| d.get(0..4))
        .map(String::from)
        .unwrap_or_else(|| Utc::now().format("%Y").to_string());

    let root = match archive_root.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => {
            if r.contains("..") {
                return Err(CoreError::InvalidParameter(
                    "archive_root must not contain '..'".to_string(),
                ));
            }
            PathBuf::from(r)
        }
        None => {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            base.join("ocrcraft").join("archive")
        }
    };

    let dest_dir = root.join(&classification.category).join(&year);
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| CoreError::Processing(format!("failed creating archive folder: {e}")))?;

    let mut copied_source = None;
    if let Some(src_raw) = source_path.map(str::trim).filter(|s| !s.is_empty()) {
        if src_raw.contains("..") {
            return Err(CoreError::InvalidParameter(
                "source_path must not contain '..'".to_string(),
            ));
        }
        let src = Path::new(src_raw);
        if src.exists() && src.is_file() {
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("bin");
            let stem = classification.suggested_filename.trim_end_matches(".md");
            let dest_src = dest_dir.join(format!("{stem}.{ext}"));
            std::fs::copy(src, &dest_src)
                .map_err(|e| CoreError::Processing(format!("failed copying source file: {e}")))?;
            copied_source = Some(dest_src.to_string_lossy().into_owned());
        }
    }

    let md_path = dest_dir.join(&classification.suggested_filename);
    let md_body = format!(
        "---\ntitle: \"{}\"\ncategory: \"{}\"\ntags: [{}]\ndate: \"{}\"\n---\n\n# {}\n\n{}\n",
        title.replace('"', "'"),
        classification.category,
        classification
            .suggested_tags
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect::<Vec<_>>()
            .join(", "),
        classification.detected_date.as_deref().unwrap_or("unknown"),
        title,
        text.trim()
    );
    std::fs::write(&md_path, md_body)
        .map_err(|e| CoreError::Processing(format!("failed writing organized markdown: {e}")))?;

    Ok(FileOrganizeReport {
        category: classification.category.clone(),
        destination_dir: dest_dir.to_string_lossy().into_owned(),
        copied_source,
        markdown_path: md_path.to_string_lossy().into_owned(),
        classification,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifier_detects_tax_invoice_date_and_amount() {
        let rep = classify_document(
            "Vienna Energy Bill",
            "Rechnung 14.11.2026\nFinanzamt Steuer Nr 123\nTotal EUR 148.90",
        );
        assert_eq!(rep.category, "tax");
        assert_eq!(rep.detected_date.as_deref(), Some("2026-11-14"));
        assert_eq!(rep.detected_amount.as_deref(), Some("EUR 148.90"));
        assert!(rep.suggested_tags.iter().any(|t| t == "invoice"));
        assert!(rep.suggested_slug.starts_with("ocr/tax/2026-11-14-"));
    }

    #[test]
    fn organizer_files_markdown_into_category_year_tree() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_org_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rep = organize_and_file(
            "Lease Agreement",
            "Contract signed on 2026-05-01 between Party A and Party B.",
            None,
            Some(&dir.to_string_lossy()),
        )?;
        assert_eq!(rep.category, "contract");
        assert!(Path::new(&rep.markdown_path).exists());
        assert!(rep.destination_dir.contains("2026"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
