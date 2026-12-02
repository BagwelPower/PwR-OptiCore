//! Installed Store (packaged) apps of the user, via
//! `Windows.Management.Deployment.PackageManager`.

use serde::{Deserialize, Serialize};

use super::error::SysResult;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Package name, e.g. `Microsoft.BingNews`.
    pub name: String,
    /// Package family name (used for the Store link to reinstall).
    pub family: String,
    /// Full name (needed to remove it).
    pub full_name: String,
    pub display_name: String,
    pub publisher: String,
}

pub trait AppsBackend: Send + Sync {
    /// Packages installed for the user this process runs as (frameworks
    /// and resource packages excluded).
    fn list(&self) -> SysResult<Vec<InstalledApp>>;
    /// Uninstalls a package for that user (waits for completion).
    fn remove(&self, full_name: &str) -> SysResult<()>;
}

#[cfg(windows)]
pub use native::NativeApps;

#[cfg(windows)]
mod native {
    use windows::Management::Deployment::PackageManager;
    use windows::core::HSTRING;

    use super::*;
    use crate::sys::com::ComApartment;
    use crate::sys::error::SysError;

    #[derive(Debug, Default)]
    pub struct NativeApps;

    impl AppsBackend for NativeApps {
        fn list(&self) -> SysResult<Vec<InstalledApp>> {
            let _com = ComApartment::enter()?;
            let err = |op, e: &windows::core::Error| SysError::from_win(op, "packages", e);
            let pm = PackageManager::new().map_err(|e| err("create package manager", &e))?;
            // An empty SID means the current user.
            let packages = pm
                .FindPackagesByUserSecurityId(&HSTRING::new())
                .map_err(|e| err("list packages", &e))?;
            let it = packages.First().map_err(|e| err("list packages", &e))?;
            let mut out = Vec::new();
            while it.HasCurrent().unwrap_or(false) {
                if let Ok(p) = it.Current() {
                    let skip =
                        p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(true);
                    if !skip && let Ok(id) = p.Id() {
                        out.push(InstalledApp {
                            name: id.Name().map(|s| s.to_string_lossy()).unwrap_or_default(),
                            family: id
                                .FamilyName()
                                .map(|s| s.to_string_lossy())
                                .unwrap_or_default(),
                            full_name: id
                                .FullName()
                                .map(|s| s.to_string_lossy())
                                .unwrap_or_default(),
                            display_name: p
                                .DisplayName()
                                .map(|s| s.to_string_lossy())
                                .unwrap_or_default(),
                            publisher: id
                                .Publisher()
                                .map(|s| s.to_string_lossy())
                                .unwrap_or_default(),
                        });
                    }
                }
                if !it.MoveNext().unwrap_or(false) {
                    break;
                }
            }
            Ok(out)
        }

        fn remove(&self, full_name: &str) -> SysResult<()> {
            let _com = ComApartment::enter()?;
            let err = |op, e: &windows::core::Error| SysError::from_win(op, full_name, e);
            let pm = PackageManager::new().map_err(|e| err("create package manager", &e))?;
            pm.RemovePackageAsync(&HSTRING::from(full_name))
                .and_then(|op| op.join())
                .map_err(|e| err("remove package", &e))?;
            tracing::info!(package = full_name, "package removed");
            Ok(())
        }
    }
}
