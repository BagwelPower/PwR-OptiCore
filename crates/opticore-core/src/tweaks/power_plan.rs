//! Power plan: High performance and Ultimate Performance.
//!
//! The built-in GUIDs are documented by Microsoft (`powercfg /list`):
//! Balanced `381b4222-…`, High performance `8c5e7fda-…`. Ultimate
//! Performance (`e9a42b02-…`, Windows 10 1803+) is a hidden template that
//! has to be duplicated before it can be activated
//! (`powercfg -duplicatescheme e9a42b02-…`). On some laptops (Modern Standby)
//! High performance is hidden as well; it is then duplicated the same way.
//! Undo re-activates the previous plan and deletes any plan we created.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::power::Guid;
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

/// Windows 10 1803, first build with Ultimate Performance.
const ULTIMATE_MIN_BUILD: u32 = 17134;

fn activate(tx: &mut Transaction<'_>, template: Guid) -> Result<()> {
    let listed = tx
        .system()
        .power
        .list_schemes()?
        .iter()
        .any(|s| s.guid == template);
    let target = if listed {
        template
    } else {
        tx.duplicate_power_scheme(template)?
    };
    tx.set_active_power_scheme(target)
}

/// Is the active plan `template` or a copy of it (same friendly name)?
fn active_is(sys: &System, template: Guid) -> Result<bool> {
    let active = sys.power.active_scheme()?;
    if active == template {
        return Ok(true);
    }
    let name = sys.power.scheme_name(template)?;
    Ok(name.is_some() && sys.power.scheme_name(active)? == name)
}

pub struct HighPerformance;

impl Tweak for HighPerformance {
    fn id(&self) -> &'static str {
        "power.high_performance"
    }
    fn name(&self) -> String {
        tr("tweak.power.high.name")
    }
    fn description(&self) -> String {
        tr("tweak.power.high.desc")
    }
    fn category(&self) -> Category {
        Category::Power
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Gaming]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(if active_is(sys, Guid::HIGH_PERFORMANCE)? {
            TweakStatus::Applied
        } else {
            TweakStatus::NotApplied
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        activate(tx, Guid::HIGH_PERFORMANCE)
    }
    fn exclusive_group(&self) -> Option<&'static str> {
        Some("power_plan")
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(
            "PowerSetActiveScheme {} (High performance); duplicated first if hidden",
            Guid::HIGH_PERFORMANCE
        )]
    }
}

pub struct UltimatePerformance;

impl Tweak for UltimatePerformance {
    fn id(&self) -> &'static str {
        "power.ultimate_performance"
    }
    fn name(&self) -> String {
        tr("tweak.power.ultimate.name")
    }
    fn description(&self) -> String {
        tr("tweak.power.ultimate.desc")
    }
    fn category(&self) -> Category {
        Category::Power
    }
    fn risk(&self) -> Risk {
        Risk::Medium
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.build >= ULTIMATE_MIN_BUILD {
            Support::Supported
        } else {
            Support::Unsupported {
                reason_key: "support.requires_newer_build",
            }
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(if active_is(sys, Guid::ULTIMATE_PERFORMANCE)? {
            TweakStatus::Applied
        } else {
            TweakStatus::NotApplied
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        activate(tx, Guid::ULTIMATE_PERFORMANCE)
    }
    fn exclusive_group(&self) -> Option<&'static str> {
        Some("power_plan")
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(
            "PowerDuplicateScheme {} (Ultimate Performance template) + PowerSetActiveScheme; undo deletes the copy",
            Guid::ULTIMATE_PERFORMANCE
        )]
    }
}
