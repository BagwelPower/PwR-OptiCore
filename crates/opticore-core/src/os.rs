//! Windows version and edition detection.
//!
//! Read from `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`, which is
//! what `winver` shows and is not affected by application compatibility
//! shims. Note that `ProductName` still says "Windows 10" on Windows 11, so
//! the major release is derived from the build number (Windows 11 starts at
//! build 22000).

use serde::{Deserialize, Serialize};

use crate::sys::SysResult;
use crate::sys::registry::{RegKey, RegistryBackend};

pub const CURRENT_VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// First Windows 11 build.
pub const WIN11_FIRST_BUILD: u32 = 22000;
/// Windows 10 1607 (Anniversary Update), the minimum supported version.
pub const WIN10_1607_BUILD: u32 = 14393;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edition {
    Home,
    Pro,
    Enterprise,
    Education,
    Server,
    Other,
}

impl Edition {
    /// Maps the `EditionID` registry value.
    pub fn from_edition_id(id: &str) -> Self {
        let id = id.to_ascii_lowercase();
        if id.starts_with("server") {
            Edition::Server
        } else if id.starts_with("core") {
            // Core, CoreN, CoreSingleLanguage, CoreCountrySpecific
            Edition::Home
        } else if id.starts_with("professional") {
            // Professional, ProfessionalN, ProfessionalWorkstation, ProfessionalEducation
            Edition::Pro
        } else if id.starts_with("enterprise") || id.starts_with("iotenterprise") {
            // Enterprise, EnterpriseN, EnterpriseS (LTSC), IoTEnterprise
            Edition::Enterprise
        } else if id.starts_with("education") {
            Edition::Education
        } else {
            Edition::Other
        }
    }

    /// Enterprise and Education honour policies that Home/Pro ignore (for
    /// example `AllowTelemetry = 0`).
    pub fn is_enterprise_class(self) -> bool {
        matches!(
            self,
            Edition::Enterprise | Edition::Education | Edition::Server
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsInfo {
    pub build: u32,
    /// Update build revision ("UBR"), e.g. the `.3570` in 19045.3570.
    pub revision: u32,
    pub edition: Edition,
    pub edition_id: String,
    /// "22H2", "23H2"... (`DisplayVersion`, or `ReleaseId` on older builds).
    pub display_version: String,
    pub product_name: String,
}

impl OsInfo {
    pub fn is_windows11(&self) -> bool {
        self.build >= WIN11_FIRST_BUILD
    }

    pub fn is_supported_version(&self) -> bool {
        self.build >= WIN10_1607_BUILD
    }

    /// "Windows 11 Pro 23H2 (22631.3007)"
    pub fn display_name(&self) -> String {
        // Replace the misleading "Windows 10" ProductName on Windows 11.
        let product = if self.is_windows11() {
            self.product_name.replacen("Windows 10", "Windows 11", 1)
        } else {
            self.product_name.clone()
        };
        let mut s = product;
        if !self.display_version.is_empty() {
            s.push(' ');
            s.push_str(&self.display_version);
        }
        s.push_str(&format!(" ({}.{})", self.build, self.revision));
        s
    }

    pub fn detect(reg: &dyn RegistryBackend) -> SysResult<Self> {
        let key = RegKey::hklm(CURRENT_VERSION_KEY);
        let string = |name: &str| -> SysResult<String> {
            Ok(reg
                .get_value(&key, name)?
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default())
        };
        let build = string("CurrentBuildNumber")?.trim().parse().unwrap_or(0);
        let revision = reg
            .get_value(&key, "UBR")?
            .and_then(|v| v.as_dword())
            .unwrap_or(0);
        let edition_id = string("EditionID")?;
        let mut display_version = string("DisplayVersion")?;
        if display_version.is_empty() {
            display_version = string("ReleaseId")?;
        }
        Ok(Self {
            build,
            revision,
            edition: Edition::from_edition_id(&edition_id),
            edition_id,
            display_version,
            product_name: string("ProductName")?,
        })
    }

    /// A fixed value for tests.
    pub fn sample(build: u32, edition: Edition) -> Self {
        Self {
            build,
            revision: 0,
            edition,
            edition_id: format!("{edition:?}"),
            display_version: String::new(),
            product_name: "Windows 10 Pro".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::mock::MockSystem;
    use crate::sys::registry::RegValue;

    #[test]
    fn edition_mapping() {
        assert_eq!(Edition::from_edition_id("Core"), Edition::Home);
        assert_eq!(
            Edition::from_edition_id("CoreSingleLanguage"),
            Edition::Home
        );
        assert_eq!(Edition::from_edition_id("Professional"), Edition::Pro);
        assert_eq!(
            Edition::from_edition_id("ProfessionalWorkstation"),
            Edition::Pro
        );
        assert_eq!(Edition::from_edition_id("EnterpriseS"), Edition::Enterprise);
        assert_eq!(
            Edition::from_edition_id("IoTEnterprise"),
            Edition::Enterprise
        );
        assert_eq!(Edition::from_edition_id("Education"), Edition::Education);
        assert_eq!(Edition::from_edition_id("ServerStandard"), Edition::Server);
        assert_eq!(Edition::from_edition_id("Something"), Edition::Other);
    }

    #[test]
    fn detect_windows11_from_registry() {
        let key = RegKey::hklm(CURRENT_VERSION_KEY);
        let m = MockSystem::new()
            .with_value(&key, "CurrentBuildNumber", RegValue::String("22631".into()))
            .with_value(&key, "UBR", RegValue::Dword(3007))
            .with_value(&key, "EditionID", RegValue::String("Professional".into()))
            .with_value(&key, "DisplayVersion", RegValue::String("23H2".into()))
            .with_value(
                &key,
                "ProductName",
                RegValue::String("Windows 10 Pro".into()),
            );
        let os = OsInfo::detect(&m).unwrap();
        assert!(os.is_windows11());
        assert_eq!(os.edition, Edition::Pro);
        assert_eq!(os.display_name(), "Windows 11 Pro 23H2 (22631.3007)");
    }

    #[test]
    fn detect_old_windows10_uses_release_id() {
        let key = RegKey::hklm(CURRENT_VERSION_KEY);
        let m = MockSystem::new()
            .with_value(&key, "CurrentBuildNumber", RegValue::String("14393".into()))
            .with_value(&key, "EditionID", RegValue::String("Core".into()))
            .with_value(&key, "ReleaseId", RegValue::String("1607".into()))
            .with_value(
                &key,
                "ProductName",
                RegValue::String("Windows 10 Home".into()),
            );
        let os = OsInfo::detect(&m).unwrap();
        assert!(!os.is_windows11());
        assert!(os.is_supported_version());
        assert_eq!(os.display_version, "1607");
        assert_eq!(os.edition, Edition::Home);
    }
}
