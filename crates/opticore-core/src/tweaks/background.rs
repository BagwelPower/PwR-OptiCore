//! Things that keep running in the background and hold memory although the
//! user is not using them. Each one is a documented machine policy value.
//!
//! - Microsoft Edge "startup boost" (`StartupBoostEnabled`, Edge 88+) starts
//!   Edge processes at sign-in so the browser opens faster; they stay in
//!   memory even if Edge is never opened.
//! - Microsoft Edge background mode (`BackgroundModeEnabled`, Edge 77+)
//!   keeps Edge processes running after the last window is closed.
//!   Both: `HKLM\SOFTWARE\Policies\Microsoft\Edge`, REG_DWORD, 0 = off.
//!   Source: Microsoft Edge browser policy reference.
//! - Widgets (Windows 11 21H2+, Pro/Enterprise/Education):
//!   `HKLM\SOFTWARE\Policies\Microsoft\Dsh\AllowNewsAndInterests = 0`
//!   (Policy CSP NewsAndInterests/AllowNewsAndInterests, "Not allowed").
//! - News and interests on the taskbar (Windows 10 Pro/Enterprise/
//!   Education): `HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Feeds\
//!   EnableFeeds = 0` (Policy CSP Feeds/FeedsEnabled, ADMX Feeds.admx).
//!
//! Setting any Edge policy makes Edge show "Your browser is managed by your
//! organization"; the description says so.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::{Edition, OsInfo};
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::registry::{RegKey, RegValue};
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

/// Which Windows versions and editions honour the policy.
#[derive(Clone, Copy)]
pub enum Requires {
    /// Every supported Windows 10/11 edition.
    Any,
    /// Windows 11, Pro or above.
    Win11Pro,
    /// Windows 10 (not 11), Pro or above.
    Win10Pro,
}

/// A single machine policy value; "applied" when it holds `data`.
pub struct PolicyValue {
    id: &'static str,
    key_name: &'static str,
    key: &'static str,
    value: &'static str,
    data: u32,
    risk: Risk,
    profiles: &'static [ProfileId],
    requires: Requires,
    /// Another tweak's id when this one is a version-specific variant.
    note: &'static str,
}

pub const EDGE_KEY: &str = r"SOFTWARE\Policies\Microsoft\Edge";

pub static EDGE_STARTUP_BOOST: PolicyValue = PolicyValue {
    id: "background.edge_startup_boost_off",
    key_name: "edge_startup_boost",
    key: EDGE_KEY,
    value: "StartupBoostEnabled",
    data: 0,
    risk: Risk::Low,
    profiles: &[ProfileId::Gaming, ProfileId::LowEnd],
    requires: Requires::Any,
    note: "Microsoft Edge 88+",
};

pub static EDGE_BACKGROUND: PolicyValue = PolicyValue {
    id: "background.edge_background_off",
    key_name: "edge_background",
    key: EDGE_KEY,
    value: "BackgroundModeEnabled",
    data: 0,
    risk: Risk::Low,
    profiles: &[ProfileId::Gaming, ProfileId::LowEnd],
    requires: Requires::Any,
    note: "Microsoft Edge 77+",
};

pub static WIDGETS: PolicyValue = PolicyValue {
    id: "background.widgets_off",
    key_name: "widgets",
    key: r"SOFTWARE\Policies\Microsoft\Dsh",
    value: "AllowNewsAndInterests",
    data: 0,
    risk: Risk::Low,
    profiles: &[ProfileId::LowEnd, ProfileId::Privacy],
    requires: Requires::Win11Pro,
    note: "Policy CSP NewsAndInterests/AllowNewsAndInterests",
};

pub static NEWS_AND_INTERESTS: PolicyValue = PolicyValue {
    id: "background.news_interests_off",
    key_name: "news_interests",
    key: r"SOFTWARE\Policies\Microsoft\Windows\Windows Feeds",
    value: "EnableFeeds",
    data: 0,
    risk: Risk::Low,
    profiles: &[ProfileId::LowEnd, ProfileId::Privacy],
    requires: Requires::Win10Pro,
    note: "Policy CSP Feeds/FeedsEnabled",
};

impl Tweak for PolicyValue {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> String {
        tr(&format!("tweak.bg.{}.name", self.key_name))
    }
    fn description(&self) -> String {
        tr(&format!("tweak.bg.{}.desc", self.key_name))
    }
    fn category(&self) -> Category {
        Category::Performance
    }
    fn risk(&self) -> Risk {
        self.risk
    }
    fn profiles(&self) -> &'static [ProfileId] {
        self.profiles
    }
    fn support(&self, os: &OsInfo) -> Support {
        let pro = os.edition != Edition::Home;
        match self.requires {
            Requires::Any => Support::Supported,
            Requires::Win11Pro if !os.is_windows11() => Support::Unsupported {
                reason_key: "support.requires_win11",
            },
            Requires::Win10Pro if os.is_windows11() => Support::Unsupported {
                reason_key: "support.windows10_only",
            },
            _ if !pro => Support::Unsupported {
                reason_key: "support.requires_pro",
            },
            _ => Support::Supported,
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(
            match sys
                .registry
                .get_value(&RegKey::hklm(self.key), self.value)?
            {
                Some(RegValue::Dword(d)) if d == self.data => TweakStatus::Applied,
                _ => TweakStatus::NotApplied,
            },
        )
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_registry(
            &RegKey::hklm(self.key),
            self.value,
            RegValue::Dword(self.data),
        )
    }
    fn technical_details(&self) -> Vec<String> {
        vec![
            format!(
                r"HKLM\{}\{} = REG_DWORD {}",
                self.key, self.value, self.data
            ),
            self.note.to_owned(),
        ]
    }
}
