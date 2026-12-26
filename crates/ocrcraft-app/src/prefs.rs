use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::scan_ui::ENGINES;
use crate::theme::NavLayout;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPrefs {
    pub show_welcome_on_startup: bool,
    pub nav_layout: NavLayout,
    pub locale: String,
    pub default_engine: String,
    /// Tag of the language for the Windows reader; empty for the languages of the user.
    pub ocr_language: String,
    pub default_scan_source: String,
    pub duplex: bool,
    pub auto_split_book_spread: bool,
    pub book_rtl_order: bool,
    pub auto_ocr_after_scan: bool,
    pub ollama_host: String,
    pub ollama_model: String,
    pub chat_dock_open: bool,
    pub chat_personality: String,
    pub escl_scanner_url: String,
    pub watch_on: bool,
    pub watch_folder: String,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            show_welcome_on_startup: true,
            nav_layout: NavLayout::Sidebar,
            locale: "en".to_string(),
            default_engine: "auto".to_string(),
            ocr_language: String::new(),
            default_scan_source: "default".to_string(),
            duplex: false,
            auto_split_book_spread: true,
            book_rtl_order: false,
            auto_ocr_after_scan: true,
            ollama_host: std::env::var("OLLAMA_HOST")
                .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string()),
            ollama_model: std::env::var("OCRCRAFT_OLLAMA_MODEL")
                .unwrap_or_else(|_| "qwen2.5vl:7b".to_string()),
            chat_dock_open: false,
            chat_personality: "archivist".to_string(),
            escl_scanner_url: String::new(),
            watch_on: false,
            watch_folder: String::new(),
        }
    }
}

pub fn default_prefs_path() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|base| PathBuf::from(base).join("ocrcraft").join("prefs.json"))
}

pub fn load_prefs(path: Option<&Path>) -> AppPrefs {
    let Some(p) = path else {
        return AppPrefs::default();
    };
    let Ok(raw) = std::fs::read_to_string(p) else {
        return AppPrefs::default();
    };
    let mut prefs = serde_json::from_str::<AppPrefs>(&raw).unwrap_or_default();
    if !ENGINES.contains(&prefs.default_engine.as_str()) {
        // Earlier versions offered a test engine that only makes up text.
        prefs.default_engine = "auto".to_string();
    }
    prefs
}

pub fn save_prefs(path: Option<&Path>, prefs: &AppPrefs) {
    let Some(p) = path else { return };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(p, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_test_engine_is_not_used_any_more() {
        let dir = std::env::temp_dir().join(format!("ocrcraft_prefs_demo_{}", std::process::id()));
        let p = dir.join("prefs.json");
        let saved = AppPrefs {
            default_engine: "demo".to_string(),
            ..AppPrefs::default()
        };
        save_prefs(Some(&p), &saved);
        assert_eq!(load_prefs(Some(&p)).default_engine, "auto");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn app_prefs_roundtrip_all_fields() {
        let dir = std::env::temp_dir().join(format!("ocrcraft_prefs_rt_{}", std::process::id()));
        let p = dir.join("prefs.json");
        let _ = std::fs::remove_dir_all(&dir);

        let prefs = AppPrefs {
            show_welcome_on_startup: false,
            nav_layout: NavLayout::Topbar,
            locale: "de".to_string(),
            default_engine: "winrt".to_string(),
            ocr_language: "ja".to_string(),
            default_scan_source: "feeder".to_string(),
            duplex: true,
            auto_split_book_spread: true,
            book_rtl_order: true,
            auto_ocr_after_scan: false,
            ollama_host: "http://127.0.0.1:11434".to_string(),
            ollama_model: "llama3.2-vision".to_string(),
            chat_dock_open: true,
            chat_personality: "legal_hawk".to_string(),
            escl_scanner_url: "http://192.168.1.50:8080".to_string(),
            watch_on: true,
            watch_folder: "D:/Scans".to_string(),
        };
        save_prefs(Some(&p), &prefs);
        let loaded = load_prefs(Some(&p));
        assert!(!loaded.show_welcome_on_startup);
        assert_eq!(loaded.nav_layout, NavLayout::Topbar);
        assert_eq!(loaded.locale, "de");
        assert_eq!(loaded.ocr_language, "ja");
        assert!(!loaded.auto_ocr_after_scan);
        assert_eq!(loaded.ollama_model, "llama3.2-vision");
        assert!(loaded.chat_dock_open);
        assert_eq!(loaded.chat_personality, "legal_hawk");
        assert_eq!(loaded.escl_scanner_url, "http://192.168.1.50:8080");
        assert!(loaded.watch_on);
        assert_eq!(loaded.watch_folder, "D:/Scans");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
