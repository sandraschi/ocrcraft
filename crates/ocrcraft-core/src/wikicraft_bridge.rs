use std::path::PathBuf;
use std::process::Command as ProcessCommand;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::organizer::classify_document;
use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiPublishReport {
    pub slug: String,
    pub title: String,
    pub category: String,
    pub wiki_links: Vec<String>,
    pub delivered_via: String,
    pub export_path: String,
    pub cli_output: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiSearchHit {
    pub id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiSearchReport {
    pub query: String,
    pub source: String,
    pub hits: Vec<WikiSearchHit>,
}

fn find_wikicraft_bin() -> Option<PathBuf> {
    if let Ok(env_bin) = std::env::var("WIKICRAFT_BIN") {
        let p = PathBuf::from(env_bin.trim());
        if p.exists() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) {
        "wikicraft-mcp.exe"
    } else {
        "wikicraft-mcp"
    };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            b => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

pub fn publish_to_wikicraft(
    title: &str,
    ocr_text: &str,
    slug_override: Option<&str>,
    source_path: Option<&str>,
    tags: &[String],
    inbox_override: Option<&str>,
) -> Result<WikiPublishReport, CoreError> {
    let trimmed_title = title.trim();
    if trimmed_title.is_empty() {
        return Err(CoreError::InvalidParameter(
            "title must not be empty when publishing to WikiCraft".to_string(),
        ));
    }
    if ocr_text.trim().is_empty() {
        return Err(CoreError::InvalidParameter(
            "ocr_text must not be empty when publishing to WikiCraft".to_string(),
        ));
    }

    let cls = classify_document(trimmed_title, ocr_text);
    let slug = slug_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| cls.suggested_slug.clone());

    let mut all_tags = cls.suggested_tags.clone();
    for t in tags {
        let clean = t.trim().to_ascii_lowercase();
        if !clean.is_empty() && !all_tags.iter().any(|x| x == &clean) {
            all_tags.push(clean);
        }
    }

    let wiki_links: Vec<String> = all_tags.iter().map(|t| format!("[[ocr/{t}]]")).collect();

    let markdown = format!(
        "---\ntitle: \"{}\"\nsource: \"{}\"\ncategory: \"{}\"\ncaptured_at: \"{}\"\ntags: [{}]\n---\n\n# {}\n\nRelated: {}\n\n{}\n",
        trimmed_title.replace('"', "'"),
        source_path.unwrap_or("ocrcraft"),
        cls.category,
        Utc::now().to_rfc3339(),
        all_tags
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect::<Vec<_>>()
            .join(", "),
        trimmed_title,
        wiki_links.join(" "),
        ocr_text.trim()
    );

    // Always write a durable Markdown file to the WikiCraft export inbox
    let inbox_dir = match inbox_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var("WIKICRAFT_INBOX_DIR").ok().map(PathBuf::from))
    {
        Some(p) => p,
        None => {
            let base = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir());
            base.join("ocrcraft").join("wikicraft-export")
        }
    };
    let safe_base = slug.replace(['/', '\\'], "_");
    std::fs::create_dir_all(&inbox_dir)
        .map_err(|e| CoreError::Processing(format!("failed creating wikicraft export dir: {e}")))?;
    let mut counter: u32 = 1;
    let export_path = loop {
        let fname = if counter == 1 {
            format!("{safe_base}.md")
        } else {
            format!("{safe_base}_{counter}.md")
        };
        let cand = inbox_dir.join(fname);
        if !cand.exists() {
            break cand;
        }
        counter = counter.saturating_add(1);
    };
    std::fs::write(&export_path, &markdown)
        .map_err(|e| CoreError::Processing(format!("failed writing wikicraft markdown: {e}")))?;

    // If wikicraft-mcp binary is present locally (and not in inbox-only test mode), push directly
    let mut delivered_via = "markdown-inbox".to_string();
    let mut cli_output = None;

    if inbox_override.is_none() {
        if let Some(bin) = find_wikicraft_bin() {
            if let Ok(output) = crate::scanner::hide_console(&mut ProcessCommand::new(bin))
                .args(["page-save", &slug, trimmed_title, &markdown])
                .output()
            {
                if output.status.success() {
                    delivered_via = "wikicraft-mcp-cli".to_string();
                    cli_output = Some(String::from_utf8_lossy(&output.stdout).trim().to_string());
                } else {
                    cli_output = Some(String::from_utf8_lossy(&output.stderr).trim().to_string());
                }
            }
        }
    }

    Ok(WikiPublishReport {
        slug,
        title: trimmed_title.to_string(),
        category: cls.category,
        wiki_links,
        delivered_via,
        export_path: export_path.to_string_lossy().into_owned(),
        cli_output,
    })
}

pub fn search_wikicraft(query: &str) -> Result<WikiSearchReport, CoreError> {
    let q = query.trim();
    if q.is_empty() {
        return Err(CoreError::InvalidParameter(
            "query must not be empty".to_string(),
        ));
    }

    let base_url =
        std::env::var("WIKICRAFT_URL").unwrap_or_else(|_| "http://127.0.0.1:11261".to_string());
    let encoded_q = percent_encode_query(q);
    let url = format!(
        "{}/api/search?q={}",
        base_url.trim_end_matches('/'),
        encoded_q
    );

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .build();

    if let Ok(resp) = agent.get(&url).call() {
        if let Ok(val) = resp.into_json::<Value>() {
            let mut hits = Vec::new();
            let arr = val["results"]
                .as_array()
                .or_else(|| val["pages"].as_array())
                .or_else(|| val.as_array());
            if let Some(items) = arr {
                for item in items {
                    hits.push(WikiSearchHit {
                        id: item["id"].as_str().unwrap_or("").to_string(),
                        title: item["title"].as_str().unwrap_or("").to_string(),
                        snippet: item["snippet"]
                            .as_str()
                            .or_else(|| item["content"].as_str())
                            .unwrap_or("")
                            .chars()
                            .take(180)
                            .collect(),
                    });
                }
            }
            return Ok(WikiSearchReport {
                query: q.to_string(),
                source: "wikicraft-http".to_string(),
                hits,
            });
        }
    }

    Err(CoreError::Processing(format!(
        "WikiCraft HTTP gateway not reachable at {base_url} (start wikicraft-mcp serve --port 11261)"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_to_wikicraft_generates_frontmatter_and_wikilinks() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_wiki_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rep = publish_to_wikicraft(
            "Electricity Invoice",
            "Rechnung 2026-12-01 Total EUR 99.50",
            Some("ocr/invoice/test-bill"),
            Some("bill.png"),
            &["utilities".to_string()],
            Some(&dir.to_string_lossy()),
        )?;
        assert_eq!(rep.slug, "ocr/invoice/test-bill");
        assert!(rep.wiki_links.iter().any(|l| l == "[[ocr/utilities]]"));
        let written = std::fs::read_to_string(&rep.export_path)
            .map_err(|e| CoreError::Processing(e.to_string()))?;
        assert!(written.contains("[[ocr/utilities]]"));
        assert!(written.contains("Electricity Invoice"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn percent_encode_query_encodes_spaces_and_umlauts() {
        assert_eq!(
            percent_encode_query("Ärzte & Wien 2026"),
            "%C3%84rzte%20%26%20Wien%202026"
        );
    }
}
