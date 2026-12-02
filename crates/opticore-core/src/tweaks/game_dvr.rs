//! Windows Game Recording and Broadcasting (Game DVR / background recording).
//!
//! Policy CSP ApplicationManagement/AllowGameDVR:
//! `HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR\AllowGameDVR = 0`
//! ("Not allowed"; Pro/Enterprise/Education, Windows 10 1507+). Background
//! recording keeps encoding gameplay and costs frame rate on weaker GPUs.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::{Edition, OsInfo};
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::registry::{RegKey, RegValue};
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

pub const KEY: &str = r"SOFTWARE\Policies\Microsoft\Windows\GameDVR";
pub const VALUE: &str = "AllowGameDVR";

pub struct GameDvrOff;

impl Tweak for GameDvrOff {
    fn id(&self) -> &'static str {
        "performance.game_dvr_off"
    }
    fn name(&self) -> String {
        tr("tweak.game_dvr.name")
    }
    fn description(&self) -> String {
        tr("tweak.game_dvr.desc")
    }
    fn category(&self) -> Category {
        Category::Performance
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Gaming, ProfileId::LowEnd]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.edition == Edition::Home {
            Support::Unsupported {
                reason_key: "support.requires_pro",
            }
        } else {
            Support::Supported
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(match sys.registry.get_value(&RegKey::hklm(KEY), VALUE)? {
            Some(RegValue::Dword(0)) => TweakStatus::Applied,
            _ => TweakStatus::NotApplied,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_registry(&RegKey::hklm(KEY), VALUE, RegValue::Dword(0))
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(r"HKLM\{KEY}\{VALUE} = REG_DWORD 0 (Not allowed)")]
    }
}
