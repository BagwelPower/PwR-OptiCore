//! Translations for strings produced by the core crate (tweak names,
//! descriptions, risk/category labels...).
//!
//! The UI's own static texts are translated by Slint (`@tr` + gettext `.po`
//! files in `opticore-app/lang`). Strings that originate here use flat JSON
//! catalogs in `opticore-core/locales/<lang>.json`, embedded at compile time.
//! English is the reference catalog; a missing key falls back to English and
//! then to the key itself, so a gap never crashes or blanks the UI.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

/// A language the application ships translations for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Tr,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::En, Language::Tr];

    /// ISO 639-1 code, also used as the Slint bundled-translation name.
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Tr => "tr",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Language of the Windows display UI, English if unsupported.
    pub fn system() -> Self {
        crate::sys::locale::user_ui_language()
            .and_then(Self::from_code)
            .unwrap_or(Language::En)
    }
}

/// User preference stored in settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePref {
    #[default]
    System,
    En,
    Tr,
}

impl LanguagePref {
    pub fn resolve(self) -> Language {
        match self {
            LanguagePref::System => Language::system(),
            LanguagePref::En => Language::En,
            LanguagePref::Tr => Language::Tr,
        }
    }
}

type Catalog = HashMap<String, String>;

fn raw_catalog(lang: Language) -> &'static str {
    match lang {
        Language::En => include_str!("../locales/en.json"),
        Language::Tr => include_str!("../locales/tr.json"),
    }
}

fn catalog(lang: Language) -> &'static Catalog {
    static EN: OnceLock<Catalog> = OnceLock::new();
    static TR: OnceLock<Catalog> = OnceLock::new();
    let cell = match lang {
        Language::En => &EN,
        Language::Tr => &TR,
    };
    cell.get_or_init(|| {
        serde_json::from_str(raw_catalog(lang)).unwrap_or_else(|e| {
            // Catalogs are embedded and validated by tests; this only guards
            // against a broken build.
            tracing::error!(lang = lang.code(), error = %e, "invalid translation catalog");
            Catalog::new()
        })
    })
}

static CURRENT: RwLock<Language> = RwLock::new(Language::En);

/// Sets the language used by [`tr`].
pub fn set_language(lang: Language) {
    match CURRENT.write() {
        Ok(mut guard) => *guard = lang,
        Err(poisoned) => *poisoned.into_inner() = lang,
    }
}

/// The language currently used by [`tr`].
pub fn language() -> Language {
    match CURRENT.read() {
        Ok(guard) => *guard,
        Err(poisoned) => *poisoned.into_inner(),
    }
}

/// Translates `key` into the current language.
pub fn tr(key: &str) -> String {
    tr_in(language(), key)
}

/// Translates `key` into `lang`.
pub fn tr_in(lang: Language, key: &str) -> String {
    if let Some(s) = catalog(lang).get(key) {
        return s.clone();
    }
    if let Some(s) = catalog(Language::En).get(key) {
        tracing::warn!(
            lang = lang.code(),
            key,
            "missing translation, using English"
        );
        return s.clone();
    }
    tracing::warn!(key, "unknown translation key");
    key.to_owned()
}

/// Translates `key` and substitutes `{name}` placeholders.
pub fn tr_fmt(key: &str, args: &[(&str, &str)]) -> String {
    args.iter().fold(tr(key), |s, (name, value)| {
        s.replace(&format!("{{{name}}}"), value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(lang: Language) -> Catalog {
        serde_json::from_str(raw_catalog(lang)).unwrap()
    }

    #[test]
    fn catalogs_are_valid_json_and_have_same_keys() {
        let en = parsed(Language::En);
        for lang in Language::ALL {
            let other = parsed(lang);
            let mut missing: Vec<_> = en.keys().filter(|k| !other.contains_key(*k)).collect();
            let mut extra: Vec<_> = other.keys().filter(|k| !en.contains_key(*k)).collect();
            missing.sort();
            extra.sort();
            assert!(missing.is_empty(), "{lang:?} is missing keys: {missing:?}");
            assert!(extra.is_empty(), "{lang:?} has unknown keys: {extra:?}");
            assert!(
                other.values().all(|v| !v.trim().is_empty()),
                "{lang:?} has empty values"
            );
        }
    }

    #[test]
    fn lookup_and_fallback() {
        assert_eq!(tr_in(Language::Tr, "risk.high"), "Yüksek");
        assert_eq!(tr_in(Language::En, "risk.high"), "High");
        assert_eq!(tr_in(Language::Tr, "no.such.key"), "no.such.key");
    }

    #[test]
    fn placeholders_are_substituted() {
        let s = tr_fmt("fatal.body", &[("app", "X"), ("error", "E"), ("log", "L")]);
        assert!(s.contains('X') && s.contains('E') && s.contains('L'));
        assert!(!s.contains('{'));
    }

    #[test]
    fn language_codes_round_trip() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(lang.code()), Some(lang));
        }
        assert_eq!(LanguagePref::Tr.resolve(), Language::Tr);
        assert_eq!(LanguagePref::En.resolve(), Language::En);
    }
}
