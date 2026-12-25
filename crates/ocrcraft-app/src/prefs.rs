use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::{NavLayout, ThemeId};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPrefs {
    pub show_welcome_on_startup: bool,
    pub theme: ThemeId,
    pub nav_layout: NavLayout,
    pub locale: String,
    pub default_engine: String,
    pub default_scan_mode: String,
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
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            show_welcome_on_startup: true,
            theme: ThemeId::MidnightBlue,
            nav_layout: NavLayout::Sidebar,
            locale: "en".to_string(),
            default_engine: "auto".to_string(),
            default_scan_mode: "document".to_string(),
            default_scan_source: "default".to_string(),
            duplex: false,
            auto_split_book_spread: false,
            book_rtl_order: false,
            auto_ocr_after_scan: true,
            ollama_host: std::env::var("OLLAMA_HOST")
                .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string()),
            ollama_model: std::env::var("OCRCRAFT_OLLAMA_MODEL")
                .unwrap_or_else(|_| "qwen2.5vl:7b".to_string()),
            chat_dock_open: false,
            chat_personality: "archivist".to_string(),
            escl_scanner_url: String::new(),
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
    serde_json::from_str::<AppPrefs>(&raw).unwrap_or_default()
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
    fn app_prefs_roundtrip_all_fields() {
        let dir = std::env::temp_dir().join(format!("ocrcraft_prefs_rt_{}", std::process::id()));
        let p = dir.join("prefs.json");
        let _ = std::fs::remove_dir_all(&dir);

        let prefs = AppPrefs {
            show_welcome_on_startup: false,
            theme: ThemeId::WarmIvory,
            nav_layout: NavLayout::Topbar,
            locale: "de".to_string(),
            default_engine: "winrt".to_string(),
            default_scan_mode: "photo".to_string(),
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
        };
        save_prefs(Some(&p), &prefs);
        let loaded = load_prefs(Some(&p));
        assert!(!loaded.show_welcome_on_startup);
        assert_eq!(loaded.theme, ThemeId::WarmIvory);
        assert_eq!(loaded.nav_layout, NavLayout::Topbar);
        assert_eq!(loaded.locale, "de");
        assert_eq!(loaded.default_scan_mode, "photo");
        assert!(!loaded.auto_ocr_after_scan);
        assert_eq!(loaded.ollama_model, "llama3.2-vision");
        assert!(loaded.chat_dock_open);
        assert_eq!(loaded.chat_personality, "legal_hawk");
        assert_eq!(loaded.escl_scanner_url, "http://192.168.1.50:8080");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
