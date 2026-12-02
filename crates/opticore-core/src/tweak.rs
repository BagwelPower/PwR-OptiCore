//! The [`Tweak`] trait: the common interface of every optimisation.

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    pub fn name_key(self) -> &'static str {
        match self {
            Risk::Low => "risk.low",
            Risk::Medium => "risk.medium",
            Risk::High => "risk.high",
        }
    }

    /// Medium and High risk tweaks need an explicit confirmation screen.
    pub fn needs_confirmation(self) -> bool {
        self >= Risk::Medium
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Startup,
    Power,
    Performance,
    Visual,
    Privacy,
    Cleanup,
}

impl Category {
    pub fn name_key(self) -> &'static str {
        match self {
            Category::Startup => "category.startup",
            Category::Power => "category.power",
            Category::Performance => "category.performance",
            Category::Visual => "category.visual",
            Category::Privacy => "category.privacy",
            Category::Cleanup => "category.cleanup",
        }
    }
}

/// Whether a tweak can be used on this system. Unsupported tweaks are shown
/// greyed out with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    Supported,
    /// `reason_key` is a translation key in the core catalog.
    Unsupported {
        reason_key: &'static str,
    },
}

impl Support {
    pub fn is_supported(&self) -> bool {
        matches!(self, Support::Supported)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TweakStatus {
    /// The system is in the state the tweak produces.
    Applied,
    /// The system is in its original state.
    NotApplied,
    /// Some but not all of the tweak's settings are in place.
    Partial,
    /// Cannot be determined (e.g. a service is not installed).
    Unknown,
}

/// One optimisation. Implementations live in `tweaks/`, one per file.
///
/// Reverting is not part of the trait on purpose: every change goes through
/// the [`Transaction`], which records the previous value first, so the
/// journal can restore it generically. A tweak cannot "forget" to undo
/// something.
pub trait Tweak: Send + Sync {
    /// Stable, unique identifier (also used in journal file names, so only
    /// `[a-z0-9_.-]`).
    fn id(&self) -> &'static str;
    /// Localised name.
    fn name(&self) -> String;
    /// Localised description: what it does and what it can break.
    fn description(&self) -> String;
    fn category(&self) -> Category;
    fn risk(&self) -> Risk;
    /// Profiles in which this tweak is suggested.
    fn profiles(&self) -> &'static [ProfileId];
    /// Windows version / edition check (PROJE.md §4.8).
    fn support(&self, os: &OsInfo) -> Support;
    fn status(&self, sys: &System) -> Result<TweakStatus>;
    /// Performs the change through `tx`. Returning an error rolls back
    /// everything done so far.
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()>;
    /// Tweaks in the same group are mutually exclusive (for example the power
    /// plans): applying one first undoes the others.
    fn exclusive_group(&self) -> Option<&'static str> {
        None
    }
    /// The change can only be made for the user this process runs as (for
    /// example SystemParametersInfo settings). Such tweaks are disabled when
    /// the app runs as a different administrator than the signed-in user.
    fn applies_to_process_user(&self) -> bool {
        false
    }
    /// Technical details for the "Details" section (registry paths, service
    /// names...). Not translated.
    fn technical_details(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Validates a tweak id (used as part of journal file names).
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert!(is_valid_id("privacy.advertising_id"));
        assert!(!is_valid_id("../evil"));
        assert!(!is_valid_id("Upper"));
        assert!(!is_valid_id(""));
    }

    #[test]
    fn confirmation_levels() {
        assert!(!Risk::Low.needs_confirmation());
        assert!(Risk::Medium.needs_confirmation());
        assert!(Risk::High.needs_confirmation());
    }
}
