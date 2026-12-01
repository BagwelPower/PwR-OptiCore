//! Game Mode (Settings → Gaming → Game Mode).
//!
//! Stored per user in `HKCU\Software\Microsoft\GameBar`, DWORD
//! `AutoGameModeEnabled` (1 = on, 0 = off). On recent Windows versions the
//! value is often absent and Game Mode follows the Windows default, so an
//! absent value is reported as "unknown" rather than guessed.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::registry::{RegKey, RegValue};
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

pub const KEY: &str = r"Software\Microsoft\GameBar";
pub const VALUE: &str = "AutoGameModeEnabled";
/// Windows 10 1703 (Creators Update) introduced Game Mode.
const MIN_BUILD: u32 = 15063;

pub struct GameMode;

impl Tweak for GameMode {
    fn id(&self) -> &'static str {
        "performance.game_mode"
    }
    fn name(&self) -> String {
        tr("tweak.game_mode.name")
    }
    fn description(&self) -> String {
        tr("tweak.game_mode.desc")
    }
    fn category(&self) -> Category {
        Category::Performance
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Balanced, ProfileId::Gaming]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.build >= MIN_BUILD {
            Support::Supported
        } else {
            Support::Unsupported {
                reason_key: "support.requires_newer_build",
            }
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(match sys.registry.get_value(&RegKey::hkcu(KEY), VALUE)? {
            Some(RegValue::Dword(1)) => TweakStatus::Applied,
            Some(_) => TweakStatus::NotApplied,
            None => TweakStatus::Unknown,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_registry(&RegKey::hkcu(KEY), VALUE, RegValue::Dword(1))
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(r"HKCU\{KEY}\{VALUE} = REG_DWORD 1")]
    }
}
