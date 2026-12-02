//! Visual effects, the same switches as System Properties → Performance
//! Options → Visual Effects, applied through SystemParametersInfo so they
//! take effect immediately and are stored in the user profile by Windows.
//!
//! These do not make programs faster; they make the interface respond
//! sooner on slow hardware (no waiting for animations) and save a little
//! GPU/CPU work.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::spi::UiEffect;
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

/// Animations only; shadows, font smoothing and window contents while
/// dragging stay as they are ("custom balance").
const ANIMATIONS: [UiEffect; 9] = [
    UiEffect::ClientAreaAnimation,
    UiEffect::MinimizeAnimation,
    UiEffect::MenuAnimation,
    UiEffect::MenuFade,
    UiEffect::SelectionFade,
    UiEffect::ComboBoxAnimation,
    UiEffect::ListBoxSmoothScrolling,
    UiEffect::TooltipAnimation,
    UiEffect::TooltipFade,
];

/// Everything "Adjust for best performance" turns off that can be set
/// through SystemParametersInfo. Font smoothing (ClearType) is kept on
/// deliberately: turning it off makes text hard to read for no gain.
const ALL: [UiEffect; 12] = [
    UiEffect::ClientAreaAnimation,
    UiEffect::MinimizeAnimation,
    UiEffect::MenuAnimation,
    UiEffect::MenuFade,
    UiEffect::SelectionFade,
    UiEffect::ComboBoxAnimation,
    UiEffect::ListBoxSmoothScrolling,
    UiEffect::TooltipAnimation,
    UiEffect::TooltipFade,
    UiEffect::CursorShadow,
    UiEffect::DropShadow,
    UiEffect::DragFullWindows,
];

fn status_of(sys: &System, effects: &[UiEffect]) -> Result<TweakStatus> {
    let mut off = 0;
    for e in effects {
        if !sys.ui.get(*e)? {
            off += 1;
        }
    }
    Ok(if off == effects.len() {
        TweakStatus::Applied
    } else if off == 0 {
        TweakStatus::NotApplied
    } else {
        TweakStatus::Partial
    })
}

fn turn_off(tx: &mut Transaction<'_>, effects: &[UiEffect]) -> Result<()> {
    for e in effects {
        tx.set_ui_effect(*e, false)?;
    }
    Ok(())
}

fn details(effects: &[UiEffect]) -> Vec<String> {
    effects
        .iter()
        .map(|e| format!("SystemParametersInfo {e:?} = off (SPIF_UPDATEINIFILE | SPIF_SENDCHANGE)"))
        .collect()
}

pub struct ReduceAnimations;

impl Tweak for ReduceAnimations {
    fn id(&self) -> &'static str {
        "visual.reduce_animations"
    }
    fn name(&self) -> String {
        tr("tweak.visual.animations.name")
    }
    fn description(&self) -> String {
        tr("tweak.visual.animations.desc")
    }
    fn category(&self) -> Category {
        Category::Visual
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::LowEnd]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        status_of(sys, &ANIMATIONS)
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        turn_off(tx, &ANIMATIONS)
    }
    fn applies_to_process_user(&self) -> bool {
        true
    }
    fn technical_details(&self) -> Vec<String> {
        details(&ANIMATIONS)
    }
}

pub struct BestPerformance;

impl Tweak for BestPerformance {
    fn id(&self) -> &'static str {
        "visual.best_performance"
    }
    fn name(&self) -> String {
        tr("tweak.visual.best.name")
    }
    fn description(&self) -> String {
        tr("tweak.visual.best.desc")
    }
    fn category(&self) -> Category {
        Category::Visual
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        status_of(sys, &ALL)
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        turn_off(tx, &ALL)
    }
    fn exclusive_group(&self) -> Option<&'static str> {
        None
    }
    fn applies_to_process_user(&self) -> bool {
        true
    }
    fn technical_details(&self) -> Vec<String> {
        details(&ALL)
    }
}
