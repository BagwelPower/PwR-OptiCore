//! Exported profile files: a named list of tweak ids as JSON.
//!
//! Importing never applies anything by itself: the list is shown on the
//! Profiles page like any other profile, for review and confirmation. Only
//! ids from the built-in catalogue are accepted, so a file from someone else
//! cannot make the app do anything it would not do anyway.

use serde::{Deserialize, Serialize};

use crate::tweak::Tweak;

pub const FORMAT: u32 = 1;
pub const FILE_EXTENSION: &str = "opticore.json";
/// Refuse absurdly large files (a real one is well under 10 KB).
pub const MAX_SIZE: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileFile {
    pub format: u32,
    /// Written by (informative).
    pub app: String,
    pub app_version: String,
    pub name: String,
    pub tweaks: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileFileError {
    #[error("not a profile file: {0}")]
    Invalid(String),
    #[error("profile format {0} is newer than this version understands")]
    TooNew(u32),
    #[error("the file is too large to be a profile")]
    TooLarge,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Result of reading a profile file.
#[derive(Clone)]
pub struct Imported {
    pub name: String,
    pub tweaks: Vec<&'static dyn Tweak>,
    /// Ids that are not in this version's catalogue (ignored).
    pub unknown: Vec<String>,
}

impl ProfileFile {
    pub fn new(name: &str, ids: &[&str]) -> Self {
        Self {
            format: FORMAT,
            app: crate::APP_NAME.into(),
            app_version: crate::APP_VERSION.into(),
            name: name.chars().take(100).collect(),
            tweaks: ids.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_json())
    }

    pub fn parse(text: &str) -> Result<Imported, ProfileFileError> {
        let f: ProfileFile =
            serde_json::from_str(text).map_err(|e| ProfileFileError::Invalid(e.to_string()))?;
        if f.format > FORMAT {
            return Err(ProfileFileError::TooNew(f.format));
        }
        let mut tweaks: Vec<&'static dyn Tweak> = Vec::new();
        let mut unknown = Vec::new();
        for id in &f.tweaks {
            match crate::tweaks::find(id) {
                Some(t) if !tweaks.iter().any(|x| x.id() == t.id()) => tweaks.push(t),
                Some(_) => {}
                None => unknown.push(id.chars().take(64).collect()),
            }
        }
        let name = f
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect::<String>();
        Ok(Imported {
            name: if name.trim().is_empty() {
                "—".into()
            } else {
                name
            },
            tweaks,
            unknown,
        })
    }

    pub fn load(path: &std::path::Path) -> Result<Imported, ProfileFileError> {
        if std::fs::metadata(path)?.len() > MAX_SIZE {
            return Err(ProfileFileError::TooLarge);
        }
        Self::parse(&std::fs::read_to_string(path)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_unknown_ids() {
        let f = ProfileFile::new(
            "Gaming PC",
            &["power.high_performance", "performance.game_mode"],
        );
        let imported = ProfileFile::parse(&f.to_json()).unwrap();
        assert_eq!(imported.name, "Gaming PC");
        assert_eq!(imported.tweaks.len(), 2);

        let text = r#"{"format":1,"app":"x","app_version":"9","name":"n","tweaks":["power.high_performance","power.high_performance","evil.thing"]}"#;
        let imported = ProfileFile::parse(text).unwrap();
        assert_eq!(imported.tweaks.len(), 1, "duplicates removed");
        assert_eq!(imported.unknown, vec!["evil.thing".to_owned()]);
    }

    #[test]
    fn rejects_bad_files() {
        assert!(matches!(
            ProfileFile::parse("{}"),
            Err(ProfileFileError::Invalid(_))
        ));
        assert!(matches!(
            ProfileFile::parse(r#"{"format":99,"app":"","app_version":"","name":"","tweaks":[]}"#),
            Err(ProfileFileError::TooNew(99))
        ));
    }
}
