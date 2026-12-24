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

fn contains_keyword_boundary(haystack: &str, keyword: &str) -> bool {
    let kw = keyword.trim();
    if kw.is_empty() {
        return false;
    }
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(kw) {
        let idx = start + rel;
        let end = idx + kw.len();
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = idx + kw.chars().next().map_or(1, char::len_utf8);
    }
    false
}

fn contains_compound_stem(haystack: &str, stem: &str, exclusions: &[&str]) -> bool {
    for tok in haystack.split(|c: char| !c.is_alphanumeric()) {
        if tok.is_empty() || !tok.contains(stem) {
            continue;
        }
        if exclusions.iter().any(|ex| tok.contains(ex)) {
            continue;
        }
        return true;
    }
    false
}

pub fn classify_document(title: &str, text: &str) -> ClassificationReport {
    let combined = format!("{title}\n{text}").to_lowercase();

    // Each rule specifies (category, whole_word_keywords, german_compound_stems, stem_exclusions).
    // Short/ambiguous tokens ("vat", "tax", "dear") require word boundaries; German compound stems
    // match inside real compounds ("Einkommensteuerbescheid", "Stromrechnung", "Mietvertrag")
    // while excluding non-financial/technical false positives ("Steuerung", "Steuergeraet",
    // "Berechnung", "Beantragt").
    struct ClassifyRule {
        cat: &'static str,
        whole_words: &'static [&'static str],
        compound_stems: &'static [&'static str],
        exclusions: &'static [&'static str],
    }

    let rules: &[ClassifyRule] = &[
        ClassifyRule {
            cat: "tax",
            whole_words: &["tax", "vat", "ust-id", "w-2", "1099"],
            compound_stems: &["finanzamt", "steuer"],
            exclusions: &[
                "steuerung",
                "steuergeraet",
                "steuergerät",
                "steuerbord",
                "steuerrad",
                "steuerhebel",
                "steuerkabel",
                "steuerleitung",
                "steuersignal",
                "steuermodul",
            ],
        },
        ClassifyRule {
            cat: "invoice",
            whole_words: &["invoice", "iban", "amount due", "billing", "zahlbar"],
            compound_stems: &["rechnung"],
            exclusions: &["berechnung", "hochrechnung", "umrechnung", "fehlrechnung"],
        },
        ClassifyRule {
            cat: "receipt",
            whole_words: &["receipt", "beleg", "subtotal", "cashier", "mwst"],
            compound_stems: &["kassenbon", "quittung"],
            exclusions: &[],
        },
        ClassifyRule {
            cat: "contract",
            whole_words: &["agreement", "contract", "hereinafter", "signature", "party"],
            compound_stems: &["vertrag"],
            exclusions: &["vertragen", "vertraeglich", "verträglich"],
        },
        ClassifyRule {
            cat: "book_page",
            whole_words: &["chapter", "table of contents", "isbn"],
            compound_stems: &["kapitel"],
            exclusions: &[],
        },
        ClassifyRule {
            cat: "form",
            whole_words: &["application form", "checkbox", "signature of applicant"],
            compound_stems: &["antrag"],
            exclusions: &["beantragt", "beantragen", "beantragung"],
        },
        ClassifyRule {
            cat: "letter",
            whole_words: &["dear", "sehr geehrte", "sincerely", "mit freundlichen"],
            compound_stems: &[],
            exclusions: &[],
        },
    ];

    let mut category = "general".to_string();
    let mut tags = Vec::new();

    for rule in rules {
        let matched = rule
            .whole_words
            .iter()
            .any(|kw| contains_keyword_boundary(&combined, kw))
            || rule
                .compound_stems
                .iter()
                .any(|stem| contains_compound_stem(&combined, stem, rule.exclusions));
        if matched {
            if category == "general" {
                category = rule.cat.to_string();
            }
            if !tags.iter().any(|t| t == rule.cat) {
                tags.push(rule.cat.to_string());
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

fn allocate_unique_stem(dest_dir: &Path, base_stem: &str, source_ext: Option<&str>) -> String {
    let mut counter: u32 = 1;
    loop {
        let candidate = if counter == 1 {
            base_stem.to_string()
        } else {
            format!("{base_stem}_{counter}")
        };
        let md_exists = dest_dir.join(format!("{candidate}.md")).exists();
        let src_exists = source_ext
            .map(|ext| dest_dir.join(format!("{candidate}.{ext}")).exists())
            .unwrap_or(false);
        if !md_exists && !src_exists {
            return candidate;
        }
        counter = counter.saturating_add(1);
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

    let valid_src: Option<(&Path, &str)> =
        if let Some(src_raw) = source_path.map(str::trim).filter(|s| !s.is_empty()) {
            if src_raw.contains("..") {
                return Err(CoreError::InvalidParameter(
                    "source_path must not contain '..'".to_string(),
                ));
            }
            let src = Path::new(src_raw);
            if src.exists() && src.is_file() {
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("bin");
                Some((src, ext))
            } else {
                None
            }
        } else {
            None
        };

    let base_stem = classification.suggested_filename.trim_end_matches(".md");
    let unique_stem = allocate_unique_stem(&dest_dir, base_stem, valid_src.map(|(_, ext)| ext));

    let mut copied_source = None;
    if let Some((src, ext)) = valid_src {
        let dest_src = dest_dir.join(format!("{unique_stem}.{ext}"));
        std::fs::copy(src, &dest_src)
            .map_err(|e| CoreError::Processing(format!("failed copying source file: {e}")))?;
        copied_source = Some(dest_src.to_string_lossy().into_owned());
    }

    let md_path = dest_dir.join(format!("{unique_stem}.md"));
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
    fn classifier_excludes_german_non_financial_stem_false_positives() {
        for word in ["Berechnung", "Steuerung", "Steuergeraet", "Beantragt"] {
            let rep = classify_document("Notiz", word);
            assert_eq!(
                rep.category, "general",
                "'{word}' should classify as general, not {}",
                rep.category
            );
        }
        assert_eq!(
            classify_document("Bescheid", "Einkommensteuerbescheid 2025").category,
            "tax"
        );
        assert_eq!(
            classify_document("Energie", "Stromrechnung Q4").category,
            "invoice"
        );
        assert_eq!(
            classify_document("Wohnung", "Mietvertrag Wien").category,
            "contract"
        );
    }

    #[test]
    fn classifier_uses_whole_word_boundaries_for_german_text() {
        let rep = classify_document("Notiz", "Dies ist ein privater Brief an meine Familie.");
        assert_ne!(
            rep.category, "tax",
            "'privater' must not match substring 'vat'"
        );
        assert_eq!(rep.category, "general");

        let taxi = classify_document("Fahrt", "Taxi zum Flughafen Wien");
        assert_ne!(taxi.category, "tax", "'Taxi' must not match 'tax'");
        assert_eq!(taxi.category, "general");
    }

    #[test]
    fn classifier_handles_german_compounds_without_false_positives() {
        assert_eq!(
            classify_document("Dokument", "Einkommensteuerbescheid 2025").category,
            "tax"
        );
        assert_eq!(
            classify_document("Dokument", "Ihre Steuernummer lautet 123-456").category,
            "tax"
        );
        assert_eq!(
            classify_document("Dokument", "Stromrechnung Dezember 2026").category,
            "invoice"
        );
        assert_eq!(
            classify_document("Dokument", "Mietvertrag Wohnung Wien").category,
            "contract"
        );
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

    #[test]
    fn organizer_never_overwrites_colliding_names_and_matches_source_copy() -> Result<(), CoreError>
    {
        let dir = std::env::temp_dir().join(format!("ocrcraft_f1_collide_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src_dir = dir.join("src");
        let _ = std::fs::create_dir_all(&src_dir);
        let s1 = src_dir.join("a.txt");
        let s2 = src_dir.join("b.txt");
        let _ = std::fs::write(&s1, "source one");
        let _ = std::fs::write(&s2, "source two");

        let arch = dir.join("archive");
        let r1 = organize_and_file(
            "scan",
            "First document body",
            Some(&s1.to_string_lossy()),
            Some(&arch.to_string_lossy()),
        )?;
        let r2 = organize_and_file(
            "scan",
            "Second document body",
            Some(&s2.to_string_lossy()),
            Some(&arch.to_string_lossy()),
        )?;

        assert_ne!(r1.markdown_path, r2.markdown_path);
        assert_ne!(r1.copied_source, r2.copied_source);
        let m1 = std::fs::read_to_string(&r1.markdown_path).unwrap_or_default();
        let m2 = std::fs::read_to_string(&r2.markdown_path).unwrap_or_default();
        assert!(m1.contains("First document body"));
        assert!(m2.contains("Second document body"));
        // Sidecar and copied source must share the same unique stem
        let stem1_md = Path::new(&r1.markdown_path)
            .file_stem()
            .map(|s| s.to_os_string());
        let stem1_src = r1
            .copied_source
            .as_deref()
            .and_then(|p| Path::new(p).file_stem().map(|s| s.to_os_string()));
        assert_eq!(stem1_md, stem1_src);
        let stem2_md = Path::new(&r2.markdown_path)
            .file_stem()
            .map(|s| s.to_os_string());
        let stem2_src = r2
            .copied_source
            .as_deref()
            .and_then(|p| Path::new(p).file_stem().map(|s| s.to_os_string()));
        assert_eq!(stem2_md, stem2_src);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
