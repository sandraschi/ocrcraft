use std::collections::HashMap;

const EN_TSV: &str = include_str!("../../../i18n/en.tsv");
const EN_XA_TSV: &str = include_str!("../../../i18n/en-XA.tsv");
const AR_XB_TSV: &str = include_str!("../../../i18n/ar-XB.tsv");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    EnXa,
    ArXb,
}

impl Locale {
    pub fn from_env() -> Self {
        match std::env::var("OCRCRAFT_LOCALE").as_deref() {
            Ok("en-XA") => Self::EnXa,
            Ok("ar-XB") => Self::ArXb,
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
        let xa = parse_tsv(EN_XA_TSV);
        let xb = parse_tsv(AR_XB_TSV);
        assert!(!en.is_empty());
        assert_eq!(en.len(), xa.len());
        assert_eq!(en.len(), xb.len());
        for key in en.keys() {
            assert!(xa.contains_key(key), "missing en-XA key: {key}");
            assert!(xb.contains_key(key), "missing ar-XB key: {key}");
        }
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
