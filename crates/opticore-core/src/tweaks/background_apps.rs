//! Store (UWP) apps running in the background.
//!
//! Policy "Let Windows apps run in the background" = Force Deny:
//! `HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy\LetAppsRunInBackground = 2`
//! (Policy CSP Privacy/LetAppsRunInBackground: 0 user in control, 1 force
//! allow, 2 force deny; Pro/Enterprise/Education, Windows 10 1703+).

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::{Edition, OsInfo};
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::registry::{RegKey, RegValue};
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

pub const KEY: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy";
pub const VALUE: &str = "LetAppsRunInBackground";
const FORCE_DENY: u32 = 2;
const MIN_BUILD: u32 = 15063;

pub struct BackgroundApps;

impl Tweak for BackgroundApps {
    fn id(&self) -> &'static str {
        "performance.background_apps"
    }
    fn name(&self) -> String {
        tr("tweak.background_apps.name")
    }
    fn description(&self) -> String {
        tr("tweak.background_apps.desc")
    }
    fn category(&self) -> Category {
        Category::Performance
    }
    fn risk(&self) -> Risk {
        Risk::Medium
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::LowEnd]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.edition == Edition::Home {
            Support::Unsupported {
                reason_key: "support.requires_pro",
            }
        } else if os.build < MIN_BUILD {
            Support::Unsupported {
                reason_key: "support.requires_newer_build",
            }
        } else {
            Support::Supported
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(match sys.registry.get_value(&RegKey::hklm(KEY), VALUE)? {
            Some(RegValue::Dword(FORCE_DENY)) => TweakStatus::Applied,
            _ => TweakStatus::NotApplied,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_registry(&RegKey::hklm(KEY), VALUE, RegValue::Dword(FORCE_DENY))
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(r"HKLM\{KEY}\{VALUE} = REG_DWORD 2 (Force Deny)")]
    }
}
