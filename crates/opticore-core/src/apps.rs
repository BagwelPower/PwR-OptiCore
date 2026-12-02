//! Removing preinstalled Store apps ("bloatware").
//!
//! Only apps on a short allow-list can be removed: consumer apps and
//! promotional third-party apps that Windows installs by default. System
//! components, security software, the Store, frameworks and everyday tools
//! (Photos, Calculator, Notepad, Terminal, Paint, Edge…) are never offered.
//!
//! Removal is for the current user only (`RemovePackageAsync`), so Windows
//! stays intact for other accounts. It cannot be undone by this app — the
//! journal cannot bring an app back — but every removed app is recorded
//! with its package family name so the UI can offer a Microsoft Store link
//! to reinstall it.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::sys::apps::InstalledApp;
use crate::sys::{SysError, System};
use crate::{CoreError, Result};

/// Package names that may be removed. A trailing `*` matches a prefix.
pub const REMOVABLE: &[&str] = &[
    // Microsoft consumer apps
    "Microsoft.BingNews",
    "Microsoft.BingWeather",
    "Microsoft.BingFinance",
    "Microsoft.BingSports",
    "Microsoft.GetHelp",
    "Microsoft.Getstarted",
    "Microsoft.MicrosoftSolitaireCollection",
    "Microsoft.MicrosoftOfficeHub",
    "Microsoft.People",
    "Microsoft.WindowsFeedbackHub",
    "Microsoft.WindowsMaps",
    "Microsoft.ZuneVideo",
    "Microsoft.MixedReality.Portal",
    "Microsoft.SkypeApp",
    "Microsoft.Microsoft3DViewer",
    "Microsoft.Print3D",
    "Microsoft.MSPaint",
    "Microsoft.Todos",
    "Microsoft.PowerAutomateDesktop",
    "Microsoft.549981C3F5F10",
    "Microsoft.Windows.DevHome",
    "MicrosoftCorporationII.MicrosoftFamily",
    "Clipchamp.Clipchamp",
    // Promotional third-party apps
    "SpotifyAB.SpotifyMusic",
    "Disney.37853FC22B2CE",
    "AmazonVideo.PrimeVideo",
    "4DF9E0F8.Netflix",
    "BytedancePte.Ltd.TikTok",
    "king.com.*",
    "Facebook.*",
];

pub fn is_removable(package_name: &str) -> bool {
    REMOVABLE.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => package_name.starts_with(prefix),
        None => package_name.eq_ignore_ascii_case(p),
    })
}

/// Installed apps that may be removed, sorted by display name.
pub fn removable(sys: &System) -> Result<Vec<InstalledApp>> {
    let mut apps: Vec<InstalledApp> = sys
        .apps
        .list()?
        .into_iter()
        .filter(|a| is_removable(&a.name))
        .collect();
    apps.sort_by_key(|a| a.display_name.to_lowercase());
    apps.dedup_by(|a, b| a.full_name == b.full_name);
    Ok(apps)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedApp {
    pub family: String,
    pub name: String,
    pub display_name: String,
    /// Unix seconds.
    pub removed_at: u64,
}

pub fn removed_log_file(data_root: &Path) -> PathBuf {
    data_root.join("removed-apps.json")
}

pub fn load_removed(path: &Path) -> Vec<RemovedApp> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Removes one app (must be on the allow-list) and records it first, so a
/// reinstall link exists even if the app crashes during removal.
pub fn remove(sys: &System, app: &InstalledApp, log: &Path) -> Result<()> {
    if !is_removable(&app.name) {
        return Err(SysError::InvalidData {
            target: app.name.clone(),
            message: "not on the list of removable apps".into(),
        }
        .into());
    }
    let mut removed = load_removed(log);
    if !removed.iter().any(|r| r.family == app.family) {
        removed.push(RemovedApp {
            family: app.family.clone(),
            name: app.name.clone(),
            display_name: app.display_name.clone(),
            removed_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        });
        let json = serde_json::to_string_pretty(&removed).map_err(|source| CoreError::Json {
            path: log.to_owned(),
            source,
        })?;
        std::fs::write(log, json).map_err(|e| CoreError::io(log, e))?;
    }
    tracing::info!(package = %app.full_name, "removing app");
    sys.apps.remove(&app.full_name)?;
    Ok(())
}

/// Microsoft Store page of a package family (opens the Store app).
pub fn store_link(family: &str) -> String {
    let safe: String = family
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    format!("ms-windows-store://pdp/?PFN={safe}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::mock::MockSystem;

    #[test]
    fn allow_list() {
        assert!(is_removable("Microsoft.BingNews"));
        assert!(is_removable("king.com.CandyCrushSaga"));
        assert!(!is_removable("Microsoft.WindowsStore"));
        assert!(!is_removable("Microsoft.SecHealthUI"));
        assert!(!is_removable("Microsoft.WindowsCalculator"));
        assert!(!is_removable("Microsoft.Paint"));
        assert!(!is_removable("Microsoft.BingNewsEvil"), "exact match only");
    }

    #[test]
    fn remove_records_then_removes_and_refuses_others() {
        let m = MockSystem::new()
            .with_app("Microsoft.BingNews", "News")
            .with_app("Microsoft.WindowsStore", "Microsoft Store");
        let sys = System::mock(&m);
        let list = removable(&sys).unwrap();
        assert_eq!(list.len(), 1);
        let log =
            std::env::temp_dir().join(format!("opticore-removed-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&log);
        remove(&sys, &list[0], &log).unwrap();
        assert!(removable(&sys).unwrap().is_empty());
        let rec = load_removed(&log);
        assert_eq!(rec.len(), 1);
        assert_eq!(
            store_link(&rec[0].family),
            "ms-windows-store://pdp/?PFN=Microsoft.BingNews_8wekyb3d8bbwe"
        );

        let store = sys.apps.list().unwrap().into_iter().next().unwrap();
        assert!(remove(&sys, &store, &log).is_err());
        assert_eq!(sys.apps.list().unwrap().len(), 1, "store untouched");
        let _ = std::fs::remove_file(&log);
    }
}
