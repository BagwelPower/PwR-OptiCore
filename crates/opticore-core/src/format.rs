//! Locale-aware formatting of numbers shown to the user.

use crate::i18n::Language;

fn decimal(lang: Language, value: f64, digits: usize) -> String {
    let s = format!("{value:.digits$}");
    match lang {
        Language::Tr => s.replace('.', ","),
        Language::En => s,
    }
}

/// Bytes in binary units with the conventional Windows labels ("7,9 GB").
pub fn bytes(lang: Language, n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        let digits = if v >= 100.0 { 0 } else { 1 };
        format!("{} {}", decimal(lang, v, digits), UNITS[unit])
    }
}

/// Milliseconds as seconds ("45,1 sn" / "45.1 s").
pub fn seconds_from_ms(lang: Language, ms: u64) -> String {
    let unit = match lang {
        Language::Tr => "sn",
        Language::En => "s",
    };
    format!("{} {unit}", decimal(lang, ms as f64 / 1000.0, 1))
}

pub fn percent(lang: Language, p: f32) -> String {
    match lang {
        Language::Tr => format!("%{}", decimal(lang, f64::from(p), 0)),
        Language::En => format!("{}%", decimal(lang, f64::from(p), 0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(Language::En, 512), "512 B");
        assert_eq!(
            bytes(Language::Tr, 8 * 1024 * 1024 * 1024 - 100 * 1024 * 1024),
            "7,9 GB"
        );
        assert_eq!(bytes(Language::En, 500 * 1024 * 1024 * 1024), "500 GB");
        assert_eq!(seconds_from_ms(Language::Tr, 45_120), "45,1 sn");
        assert_eq!(seconds_from_ms(Language::En, 45_120), "45.1 s");
        assert_eq!(percent(Language::Tr, 12.4), "%12");
        assert_eq!(percent(Language::En, 12.6), "13%");
    }
}
