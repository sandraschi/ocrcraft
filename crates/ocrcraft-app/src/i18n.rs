use std::collections::HashMap;

const EN_TSV: &str = include_str!("../../../i18n/en.tsv");
const DE_TSV: &str = include_str!("../../../i18n/de.tsv");
const EN_XA_TSV: &str = include_str!("../../../i18n/en-XA.tsv");
const AR_XB_TSV: &str = include_str!("../../../i18n/ar-XB.tsv");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    De,
    EnXa,
    ArXb,
}

impl Locale {
    pub const ALL: [Self; 4] = [Self::En, Self::De, Self::EnXa, Self::ArXb];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::EnXa => "en-XA",
            Self::ArXb => "ar-XB",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::En => "English (en)",
            Self::De => "Deutsch (de)",
            Self::EnXa => "Pseudo-Locale (en-XA)",
            Self::ArXb => "RTL Pseudo (ar-XB)",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code.trim() {
            "de" | "de-DE" | "de-AT" => Self::De,
            "en-XA" => Self::EnXa,
            "ar-XB" => Self::ArXb,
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
        let de = parse_tsv(DE_TSV);
        let xa = parse_tsv(EN_XA_TSV);
        let xb = parse_tsv(AR_XB_TSV);
        assert!(!en.is_empty());
        assert_eq!(en.len(), de.len(), "de.tsv key count mismatch");
        assert_eq!(en.len(), xa.len(), "en-XA.tsv key count mismatch");
        assert_eq!(en.len(), xb.len(), "ar-XB.tsv key count mismatch");
        for key in en.keys() {
            assert!(de.contains_key(key), "missing de key: {key}");
            assert!(xa.contains_key(key), "missing en-XA key: {key}");
            assert!(xb.contains_key(key), "missing ar-XB key: {key}");
        }
        assert_ne!(Catalog::load(Locale::De).tr("menu.file"), "File");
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
