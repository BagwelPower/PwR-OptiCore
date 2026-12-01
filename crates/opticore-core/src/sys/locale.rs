//! User interface language detection.

/// Returns the ISO 639-1 code of the user's Windows display language
/// (for example `"tr"` or `"en"`), or `None` if it cannot be determined.
#[cfg(windows)]
pub fn user_ui_language() -> Option<&'static str> {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;

    // SAFETY: takes no arguments, has no preconditions and only returns a
    // LANGID value.
    let langid = unsafe { GetUserDefaultUILanguage() };
    primary_language_code(langid)
}

/// Maps a Windows LANGID to an ISO 639-1 code for the languages we ship.
#[cfg_attr(not(windows), allow(dead_code))]
fn primary_language_code(langid: u16) -> Option<&'static str> {
    // PRIMARYLANGID(langid) = langid & 0x3ff
    match langid & 0x03ff {
        0x1f => Some("tr"), // LANG_TURKISH
        0x09 => Some("en"), // LANG_ENGLISH
        _ => None,
    }
}

/// Development stand-in: parses `$LC_ALL` / `$LC_MESSAGES` / `$LANG`.
#[cfg(not(windows))]
pub fn user_ui_language() -> Option<&'static str> {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())?;
    match raw.get(..2)? {
        "tr" => Some("tr"),
        "en" => Some("en"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langid_mapping() {
        assert_eq!(primary_language_code(0x041f), Some("tr")); // tr-TR
        assert_eq!(primary_language_code(0x0409), Some("en")); // en-US
        assert_eq!(primary_language_code(0x0809), Some("en")); // en-GB
        assert_eq!(primary_language_code(0x0407), None); // de-DE
    }
}
