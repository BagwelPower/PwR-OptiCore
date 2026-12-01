//! Privacy options (PROJE.md §5 "Gizlilik menüsü"). All optional; nothing
//! is applied unless the user picks it. Registry locations are those listed
//! by Microsoft in "Manage connections from Windows operating system
//! components to Microsoft services" and "Configure Windows diagnostic data"
//! (see docs/TWEAKS.md). The DiagTrack service and the telemetry tasks are
//! not covered by Microsoft documentation and are marked medium risk.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::registry::{Hive, RegKey, RegValue};
use crate::sys::services::{ServiceConfig, StartType};
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

/// A DWORD that the tweak sets.
struct Dword {
    hive: Hive,
    path: &'static str,
    name: &'static str,
    value: u32,
}

impl Dword {
    fn key(&self) -> RegKey {
        RegKey::new(self.hive, self.path)
    }
    fn describe(&self) -> String {
        format!("{}\\{} = REG_DWORD {}", self.key(), self.name, self.value)
    }
}

fn dword_status(sys: &System, values: &[Dword]) -> Result<TweakStatus> {
    let mut set = 0;
    for v in values {
        if sys.registry.get_value(&v.key(), v.name)? == Some(RegValue::Dword(v.value)) {
            set += 1;
        }
    }
    Ok(match set {
        0 => TweakStatus::NotApplied,
        n if n == values.len() => TweakStatus::Applied,
        _ => TweakStatus::Partial,
    })
}

fn dword_apply(tx: &mut Transaction<'_>, values: &[Dword]) -> Result<()> {
    for v in values {
        tx.set_registry(&v.key(), v.name, RegValue::Dword(v.value))?;
    }
    Ok(())
}

macro_rules! common {
    ($id:literal, $key:literal, $risk:expr) => {
        fn id(&self) -> &'static str {
            $id
        }
        fn name(&self) -> String {
            tr(concat!("tweak.", $key, ".name"))
        }
        fn description(&self) -> String {
            tr(concat!("tweak.", $key, ".desc"))
        }
        fn category(&self) -> Category {
            Category::Privacy
        }
        fn risk(&self) -> Risk {
            $risk
        }
    };
}

// ---- Advertising ID --------------------------------------------------------

const ADVERTISING: [Dword; 1] = [Dword {
    hive: Hive::LocalMachine,
    path: r"SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo",
    name: "DisabledByGroupPolicy",
    value: 1,
}];

pub struct AdvertisingId;

impl Tweak for AdvertisingId {
    common!("privacy.advertising_id", "privacy.advertising", Risk::Low);
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Balanced, ProfileId::Privacy]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        dword_status(sys, &ADVERTISING)
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        dword_apply(tx, &ADVERTISING)
    }
    fn technical_details(&self) -> Vec<String> {
        ADVERTISING.iter().map(Dword::describe).collect()
    }
}

// ---- Tailored experiences ---------------------------------------------------

const TAILORED: [Dword; 1] = [Dword {
    hive: Hive::CurrentUser,
    path: r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
    name: "DisableTailoredExperiencesWithDiagnosticData",
    value: 1,
}];

/// Windows 10 1703 introduced the setting.
const TAILORED_MIN_BUILD: u32 = 15063;

pub struct TailoredExperiences;

impl Tweak for TailoredExperiences {
    common!(
        "privacy.tailored_experiences",
        "privacy.tailored",
        Risk::Low
    );
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Balanced, ProfileId::Privacy]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.build >= TAILORED_MIN_BUILD {
            Support::Supported
        } else {
            Support::Unsupported {
                reason_key: "support.requires_newer_build",
            }
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        dword_status(sys, &TAILORED)
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        dword_apply(tx, &TAILORED)
    }
    fn technical_details(&self) -> Vec<String> {
        TAILORED.iter().map(Dword::describe).collect()
    }
}

// ---- Activity history ------------------------------------------------------

const ACTIVITY: [Dword; 3] = [
    Dword {
        hive: Hive::LocalMachine,
        path: r"SOFTWARE\Policies\Microsoft\Windows\System",
        name: "EnableActivityFeed",
        value: 0,
    },
    Dword {
        hive: Hive::LocalMachine,
        path: r"SOFTWARE\Policies\Microsoft\Windows\System",
        name: "PublishUserActivities",
        value: 0,
    },
    Dword {
        hive: Hive::LocalMachine,
        path: r"SOFTWARE\Policies\Microsoft\Windows\System",
        name: "UploadUserActivities",
        value: 0,
    },
];

/// Windows 10 1803 introduced Activity History (Timeline).
const ACTIVITY_MIN_BUILD: u32 = 17134;

pub struct ActivityHistory;

impl Tweak for ActivityHistory {
    common!("privacy.activity_history", "privacy.activity", Risk::Low);
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Privacy]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.build >= ACTIVITY_MIN_BUILD {
            Support::Supported
        } else {
            Support::Unsupported {
                reason_key: "support.requires_newer_build",
            }
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        dword_status(sys, &ACTIVITY)
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        dword_apply(tx, &ACTIVITY)
    }
    fn technical_details(&self) -> Vec<String> {
        ACTIVITY.iter().map(Dword::describe).collect()
    }
}

// ---- Diagnostic data level -------------------------------------------------

const DATA_COLLECTION: &str = r"SOFTWARE\Policies\Microsoft\Windows\DataCollection";
const ALLOW_TELEMETRY: &str = "AllowTelemetry";

/// The lowest level Windows honours on this edition: 0 ("Security" /
/// diagnostic data off) only on Enterprise, Education and Server; Home and
/// Pro treat 0 as 1 ("Required"), so we write 1 there and say so.
pub fn lowest_telemetry_level(os: &OsInfo) -> u32 {
    u32::from(!os.edition.is_enterprise_class())
}

pub struct TelemetryLevel {
    /// The level written (fixed when the tweak is built for an OS).
    level: u32,
}

impl TelemetryLevel {
    pub const fn new(level: u32) -> Self {
        Self { level }
    }
}

/// Instances for both cases; [`crate::tweaks::all`] picks per edition via
/// [`TelemetryLevel::support`].
pub static TELEMETRY_REQUIRED: TelemetryLevel = TelemetryLevel::new(1);
pub static TELEMETRY_OFF: TelemetryLevel = TelemetryLevel::new(0);

impl Tweak for TelemetryLevel {
    fn id(&self) -> &'static str {
        if self.level == 0 {
            "privacy.telemetry_off"
        } else {
            "privacy.telemetry_required"
        }
    }
    fn name(&self) -> String {
        if self.level == 0 {
            tr("tweak.privacy.telemetry_off.name")
        } else {
            tr("tweak.privacy.telemetry_required.name")
        }
    }
    fn description(&self) -> String {
        if self.level == 0 {
            tr("tweak.privacy.telemetry_off.desc")
        } else {
            tr("tweak.privacy.telemetry_required.desc")
        }
    }
    fn category(&self) -> Category {
        Category::Privacy
    }
    fn risk(&self) -> Risk {
        if self.level == 0 {
            Risk::Medium
        } else {
            Risk::Low
        }
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Privacy]
    }
    fn support(&self, os: &OsInfo) -> Support {
        // Exactly one of the two is offered on any edition.
        if lowest_telemetry_level(os) == self.level {
            Support::Supported
        } else if self.level == 0 {
            Support::Unsupported {
                reason_key: "support.requires_enterprise",
            }
        } else {
            Support::Unsupported {
                reason_key: "support.superseded_enterprise",
            }
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(
            match sys
                .registry
                .get_value(&RegKey::hklm(DATA_COLLECTION), ALLOW_TELEMETRY)?
            {
                Some(RegValue::Dword(v)) if v <= self.level => TweakStatus::Applied,
                _ => TweakStatus::NotApplied,
            },
        )
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_registry(
            &RegKey::hklm(DATA_COLLECTION),
            ALLOW_TELEMETRY,
            RegValue::Dword(self.level),
        )
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(
            r"HKLM\{DATA_COLLECTION}\{ALLOW_TELEMETRY} = REG_DWORD {}",
            self.level
        )]
    }
}

// ---- DiagTrack service -----------------------------------------------------

pub const DIAGTRACK: &str = "DiagTrack";

pub struct DiagTrackService;

impl Tweak for DiagTrackService {
    common!(
        "privacy.diagtrack_service",
        "privacy.diagtrack",
        Risk::Medium
    );
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Privacy]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(match sys.services.config(DIAGTRACK)? {
            Some(c) if c.start_type == StartType::Disabled => TweakStatus::Applied,
            Some(_) => TweakStatus::NotApplied,
            None => TweakStatus::Unknown,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_service_config(
            DIAGTRACK,
            ServiceConfig {
                start_type: StartType::Disabled,
                delayed_auto_start: false,
            },
        )?;
        tx.stop_service(DIAGTRACK)
    }
    fn technical_details(&self) -> Vec<String> {
        vec![
            format!(
                "Service {DIAGTRACK} (Connected User Experiences and Telemetry): start type Disabled"
            ),
            format!("Service {DIAGTRACK}: stopped"),
        ]
    }
}

// ---- Telemetry scheduled tasks ----------------------------------------------

pub const TELEMETRY_TASKS: [&str; 4] = [
    r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser",
    r"\Microsoft\Windows\Application Experience\ProgramDataUpdater",
    r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator",
    r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip",
];

pub struct TelemetryTasks;

impl Tweak for TelemetryTasks {
    common!("privacy.telemetry_tasks", "privacy.tasks", Risk::Medium);
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Privacy]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        let mut present = 0;
        let mut disabled = 0;
        for t in TELEMETRY_TASKS {
            if let Some(enabled) = sys.tasks.is_enabled(t)? {
                present += 1;
                if !enabled {
                    disabled += 1;
                }
            }
        }
        Ok(match (present, disabled) {
            (0, _) => TweakStatus::Unknown,
            (p, d) if p == d => TweakStatus::Applied,
            (_, 0) => TweakStatus::NotApplied,
            _ => TweakStatus::Partial,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        // Not every task exists on every build (ProgramDataUpdater was
        // removed in later releases); missing ones are skipped.
        for t in TELEMETRY_TASKS {
            if tx.system().tasks.is_enabled(t)?.is_some() {
                tx.set_task_enabled(t, false)?;
            }
        }
        Ok(())
    }
    fn technical_details(&self) -> Vec<String> {
        TELEMETRY_TASKS
            .iter()
            .map(|t| format!("Scheduled task {t}: disabled (skipped if absent)"))
            .collect()
    }
}
