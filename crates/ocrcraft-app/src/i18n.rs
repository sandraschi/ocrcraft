use std::collections::HashMap;

const EN_TSV: &str = include_str!("../../../i18n/en.tsv");
const DE_TSV: &str = include_str!("../../../i18n/de.tsv");
const FR_TSV: &str = include_str!("../../../i18n/fr.tsv");
const ES_TSV: &str = include_str!("../../../i18n/es.tsv");
const JA_TSV: &str = include_str!("../../../i18n/ja.tsv");
const KO_TSV: &str = include_str!("../../../i18n/ko.tsv");
const ZH_TSV: &str = include_str!("../../../i18n/zh.tsv");
const EN_XA_TSV: &str = include_str!("../../../i18n/en-XA.tsv");
const AR_XB_TSV: &str = include_str!("../../../i18n/ar-XB.tsv");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    De,
    Fr,
    Es,
    Ja,
    Ko,
    Zh,
    EnXa,
    ArXb,
}

impl Locale {
    pub const ALL: [Self; 9] = [
        Self::En,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Ja,
        Self::Ko,
        Self::Zh,
        Self::EnXa,
        Self::ArXb,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Zh => "zh",
            Self::EnXa => "en-XA",
            Self::ArXb => "ar-XB",
        }
    }

    /// ASCII-safe display name (follows Craft i18n standard so font fallback never shows tofu).
    pub fn display_name(self) -> &'static str {
        match self {
            Self::En => "English (en)",
            Self::De => "Deutsch (de)",
            Self::Fr => "Francais (fr)",
            Self::Es => "Espanol (es)",
            Self::Ja => "Nihongo (ja)",
            Self::Ko => "Hangugeo (ko)",
            Self::Zh => "Zhongwen (zh)",
            Self::EnXa => "Pseudo-Locale (en-XA)",
            Self::ArXb => "RTL Pseudo (ar-XB)",
        }
    }

    pub fn short_code(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::De => "DE",
            Self::Fr => "FR",
            Self::Es => "ES",
            Self::Ja => "JA",
            Self::Ko => "KO",
            Self::Zh => "ZH",
            Self::EnXa => "XA",
            Self::ArXb => "XB",
        }
    }

    pub fn from_code(code: &str) -> Self {
        let trimmed = code.trim();
        if trimmed.eq_ignore_ascii_case("en-XA") {
            return Self::EnXa;
        }
        if trimmed.eq_ignore_ascii_case("ar-XB") {
            return Self::ArXb;
        }
        let base = trimmed
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match base.as_str() {
            "de" => Self::De,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "ja" => Self::Ja,
            "ko" => Self::Ko,
            "zh" => Self::Zh,
            _ => Self::En,
        }
    }
}

pub struct Catalog {
    entries: HashMap<String, String>,
}

impl Catalog {
    pub fn load(locale: Locale) -> Self {
        let raw = match locale {
            Locale::En => EN_TSV,
            Locale::De => DE_TSV,
            Locale::Fr => FR_TSV,
            Locale::Es => ES_TSV,
            Locale::Ja => JA_TSV,
            Locale::Ko => KO_TSV,
            Locale::Zh => ZH_TSV,
            Locale::EnXa => EN_XA_TSV,
            Locale::ArXb => AR_XB_TSV,
        };
        Self {
            entries: parse_tsv(raw),
        }
    }

    pub fn tr<'a>(&'a self, id: &'a str) -> &'a str {
        self.entries.get(id).map(String::as_str).unwrap_or(id)
    }
}

fn parse_tsv(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 3 && parts[0] == "@id" {
            map.insert(parts[1].to_string(), parts[2].to_string());
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_day_one_catalogs_have_matching_keys() {
        let en = parse_tsv(EN_TSV);
        assert!(!en.is_empty());
        for (name, raw) in [
            ("de", DE_TSV),
            ("fr", FR_TSV),
            ("es", ES_TSV),
            ("ja", JA_TSV),
            ("ko", KO_TSV),
            ("zh", ZH_TSV),
            ("en-XA", EN_XA_TSV),
            ("ar-XB", AR_XB_TSV),
        ] {
            let map = parse_tsv(raw);
            assert_eq!(en.len(), map.len(), "{name}.tsv key count mismatch");
            for key in en.keys() {
                assert!(map.contains_key(key), "missing {name} key: {key}");
            }
        }
        assert_ne!(Catalog::load(Locale::De).tr("menu.file"), "File");
        assert_ne!(Catalog::load(Locale::Fr).tr("menu.file"), "File");
        assert_ne!(Catalog::load(Locale::Es).tr("menu.file"), "File");
        assert_ne!(Catalog::load(Locale::Ja).tr("menu.file"), "File");
        assert_ne!(Catalog::load(Locale::Ko).tr("menu.file"), "File");
        assert_ne!(Catalog::load(Locale::Zh).tr("menu.file"), "File");
        assert_ne!(
            Catalog::load(Locale::EnXa).tr("product.name"),
            "product.name"
        );
        assert_ne!(
            Catalog::load(Locale::ArXb).tr("product.name"),
            "product.name"
        );
    }
}
