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

    const ALL_CATALOGS: [(&str, &str); 9] = [
        ("en", EN_TSV),
        ("de", DE_TSV),
        ("fr", FR_TSV),
        ("es", ES_TSV),
        ("ja", JA_TSV),
        ("ko", KO_TSV),
        ("zh", ZH_TSV),
        ("en-XA", EN_XA_TSV),
        ("ar-XB", AR_XB_TSV),
    ];

    fn extract_placeholders(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(end) = s[i + 1..].find('}') {
                    let inner = &s[i + 1..i + 1 + end];
                    if !inner.is_empty()
                        && inner.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        out.push(inner.to_string());
                    }
                    i += end + 2;
                    continue;
                }
            }
            i += 1;
        }
        out.sort();
        out
    }

    fn has_cjk(s: &str) -> bool {
        s.chars().any(|c| {
            ('\u{3040}'..='\u{30FF}').contains(&c)
                || ('\u{4E00}'..='\u{9FFF}').contains(&c)
                || ('\u{3400}'..='\u{4DBF}').contains(&c)
        })
    }

    fn has_hangul(s: &str) -> bool {
        s.chars().any(|c| {
            ('\u{AC00}'..='\u{D7AF}').contains(&c) || ('\u{1100}'..='\u{11FF}').contains(&c)
        })
    }

    #[test]
    fn all_day_one_catalogs_have_matching_keys() {
        let en = parse_tsv(EN_TSV);
        assert!(!en.is_empty());
        for (name, raw) in ALL_CATALOGS {
            if name == "en" {
                continue;
            }
            let map = parse_tsv(raw);
            assert_eq!(en.len(), map.len(), "{name}.tsv key count mismatch");
            for key in en.keys() {
                assert!(map.contains_key(key), "missing {name} key: {key}");
                let val = map.get(key).map(String::as_str).unwrap_or("");
                assert!(!val.trim().is_empty(), "empty {name} value for key: {key}");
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

    #[test]
    fn cjk_and_hangul_catalogs_use_native_scripts() {
        let en = parse_tsv(EN_TSV);
        let skip = ["product.name"];
        for (code, raw) in [("ja", JA_TSV), ("zh", ZH_TSV)] {
            let map = parse_tsv(raw);
            for key in en.keys() {
                if skip.contains(&key.as_str()) {
                    continue;
                }
                let val = map.get(key).map(String::as_str).unwrap_or("");
                assert!(
                    has_cjk(val),
                    "locale {code} key '{key}' lacks CJK script: '{val}'"
                );
            }
        }

        let ko = parse_tsv(KO_TSV);
        for key in en.keys() {
            if skip.contains(&key.as_str()) {
                continue;
            }
            let val = ko.get(key).map(String::as_str).unwrap_or("");
            assert!(
                has_hangul(val),
                "locale ko key '{key}' lacks Hangul script: '{val}'"
            );
        }
    }

    #[test]
    fn european_locales_have_distinct_translations() {
        let en = parse_tsv(EN_TSV);
        let prose_keys: Vec<&String> = en
            .iter()
            .filter(|(_, v)| v.len() >= 20 && !v.starts_with("http"))
            .map(|(k, _)| k)
            .collect();
        assert!(!prose_keys.is_empty());

        for (code, raw) in [("de", DE_TSV), ("fr", FR_TSV), ("es", ES_TSV)] {
            let map = parse_tsv(raw);
            for key in &prose_keys {
                let en_val = en.get(*key).map(String::as_str).unwrap_or("");
                let val = map.get(*key).map(String::as_str).unwrap_or("");
                assert_ne!(
                    val, en_val,
                    "locale {code} key '{key}' is untranslated English: '{val}'"
                );
            }
        }
    }

    #[test]
    fn placeholders_match_and_zero_em_dashes_across_all_catalogs() {
        let en = parse_tsv(EN_TSV);
        for (code, raw) in ALL_CATALOGS {
            assert!(
                !raw.contains('\u{2014}'),
                "locale {code} contains forbidden em dash (U+2014)"
            );
            if code == "en" {
                continue;
            }
            let map = parse_tsv(raw);
            for (k, en_val) in &en {
                if let Some(other_val) = map.get(k) {
                    assert_eq!(
                        extract_placeholders(en_val),
                        extract_placeholders(other_val),
                        "placeholder mismatch in {code} key '{k}'"
                    );
                }
            }
        }
    }
}
