//! Well-known locations used by the application.
//!
//! All state lives under `%ProgramData%\PwR-OptiCore\`. The folder is resolved
//! through the Known Folders API, not the `ProgramData` environment variable:
//! the app runs elevated and must not trust a path a standard user can
//! redirect through their own environment.

use std::path::{Path, PathBuf};

use crate::{APP_DIR_NAME, Result, sys};

/// Resolved application directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    /// Resolves the default data directory for this machine.
    pub fn resolve() -> Result<Self> {
        Ok(Self::with_root(
            sys::known_folders::program_data()?.join(APP_DIR_NAME),
        ))
    }

    /// Uses an explicit root directory (tests, portable runs).
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn journal_dir(&self) -> PathBuf {
        self.root.join("journal")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// Marker file used by the UI to detect a crash while the GPU renderer
    /// was starting (see `opticore-app`'s renderer selection).
    pub fn renderer_probe_file(&self) -> PathBuf {
        self.root.join("renderer.probe")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.root.join("instance.lock")
    }

    pub fn restore_state_file(&self) -> PathBuf {
        crate::restore::state_file(&self.root)
    }

    /// Creates the root and the sub-directories the app writes to.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [self.root.clone(), self.logs_dir(), self.journal_dir()] {
            sys::acl::ensure_not_reparse_point(&dir)?;
            std::fs::create_dir_all(&dir).map_err(|e| crate::CoreError::io(&dir, e))?;
        }
        Ok(())
    }

    /// Creates the directories and restricts them so only Administrators and
    /// SYSTEM can write (see `sys::acl`). Required before the journal is
    /// used: the elevated app trusts its contents.
    pub fn prepare(&self) -> Result<()> {
        // A data folder that already exists but was not created by an
        // elevated process may contain planted journal entries (which
        // start-up recovery would replay with administrator rights). Move
        // it aside and start clean.
        if self.root.is_dir() && !sys::acl::owned_by_admins(&self.root) {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let aside = self
                .root
                .with_file_name(format!("{}.untrusted-{stamp}", crate::APP_DIR_NAME));
            tracing::warn!(from = %self.root.display(), to = %aside.display(), "data folder not owned by administrators; quarantined");
            std::fs::rename(&self.root, &aside).map_err(|e| crate::CoreError::io(&self.root, e))?;
        }
        self.ensure_dirs()?;
        sys::acl::secure_data_dir(&self.root)?;
        // Re-check after securing: nothing below may be a link either.
        for dir in [self.logs_dir(), self.journal_dir()] {
            sys::acl::ensure_not_reparse_point(&dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_under_root() {
        let p = AppPaths::with_root("/data/PwR-OptiCore");
        assert_eq!(p.logs_dir(), Path::new("/data/PwR-OptiCore/logs"));
        assert_eq!(p.journal_dir(), Path::new("/data/PwR-OptiCore/journal"));
        assert_eq!(
            p.settings_file(),
            Path::new("/data/PwR-OptiCore/settings.json")
        );
    }

    #[test]
    fn ensure_dirs_creates_tree() {
        let tmp = std::env::temp_dir().join(format!("opticore-paths-{}", std::process::id()));
        let p = AppPaths::with_root(&tmp);
        p.ensure_dirs().unwrap();
        assert!(p.logs_dir().is_dir());
        assert!(p.journal_dir().is_dir());
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
