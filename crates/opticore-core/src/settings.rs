//! Persistent application settings (`settings.json` in the data directory).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::i18n::LanguagePref;
use crate::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    /// Follow the Windows light/dark setting.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: LanguagePref,
    pub theme: ThemePref,
    /// Always use the CPU (software) renderer. Set by the user, or advised
    /// after the GPU renderer failed to start.
    pub force_software_renderer: bool,
    /// The user turned off the update check at start-up (on by default).
    pub skip_update_check: bool,
    /// The first-start notice was shown.
    pub welcome_shown: bool,
}

impl Settings {
    /// Loads settings. A missing file yields defaults; a corrupt file is
    /// reported as an error so the caller can decide (the app logs it and
    /// continues with defaults).
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(CoreError::io(path, e)),
        };
        serde_json::from_str(&text).map_err(|source| CoreError::Json {
            path: path.to_owned(),
            source,
        })
    }

    /// Saves settings atomically (write to a temp file, then rename).
    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(|source| CoreError::Json {
            path: path.to_owned(),
            source,
        })?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| CoreError::io(&tmp, e))?;
        std::fs::rename(&tmp, path).map_err(|e| CoreError::io(path, e))?;
        tracing::info!(path = %path.display(), ?self, "settings saved");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("opticore-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn missing_file_gives_defaults() {
        let s = Settings::load(Path::new("/definitely/not/here/settings.json")).unwrap();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = tmp_file("settings-rt");
        let s = Settings {
            language: LanguagePref::Tr,
            theme: ThemePref::Dark,
            force_software_renderer: true,
            skip_update_check: true,
            welcome_shown: true,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let path = tmp_file("settings-partial");
        std::fs::write(&path, r#"{"theme":"light","future_option":42}"#).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!(s.theme, ThemePref::Light);
        assert_eq!(s.language, LanguagePref::System);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn corrupt_file_is_an_error() {
        let path = tmp_file("settings-corrupt");
        std::fs::write(&path, "{not json").unwrap();
        assert!(matches!(Settings::load(&path), Err(CoreError::Json { .. })));
        std::fs::remove_file(&path).unwrap();
    }
}
