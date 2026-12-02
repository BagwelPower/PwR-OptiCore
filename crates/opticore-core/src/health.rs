//! Health check: a short list of facts about the computer, each with what to
//! do about it. Everything here is read-only and measured, never guessed.

use crate::metrics::{DiskType, SystemReport};
use crate::sys::power::Guid;
use crate::sys::storage::{DiskHealth, PhysicalDisk};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Problem,
    Warning,
    Info,
    Good,
}

/// Where the user can do something about a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Startup,
    Cleanup,
    Performance,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    DiskUnhealthy { name: String },
    DiskWarning { name: String },
    DisksHealthy { count: usize },
    LowSpace { free: u64, total: u64, severe: bool },
    SpaceOk { free: u64 },
    Hdd,
    LongUptime { days: u64 },
    PowerSaver,
    ManyStartup { count: usize },
    SlowBoot { ms: u64 },
    Windows10EndOfSupport,
}

impl Finding {
    pub fn severity(&self) -> Severity {
        match self {
            Finding::DiskUnhealthy { .. } => Severity::Problem,
            Finding::LowSpace { severe: true, .. } => Severity::Problem,
            Finding::DiskWarning { .. }
            | Finding::LowSpace { .. }
            | Finding::Windows10EndOfSupport => Severity::Warning,
            Finding::DisksHealthy { .. } | Finding::SpaceOk { .. } => Severity::Good,
            _ => Severity::Info,
        }
    }

    pub fn action(&self) -> Action {
        match self {
            Finding::LowSpace { .. } => Action::Cleanup,
            Finding::ManyStartup { .. } | Finding::SlowBoot { .. } => Action::Startup,
            Finding::PowerSaver => Action::Performance,
            _ => Action::None,
        }
    }
}

/// Inputs the check needs besides the analysis report.
pub struct Facts<'a> {
    pub report: &'a SystemReport,
    pub disks: &'a [PhysicalDisk],
    pub active_scheme: Option<Guid>,
    pub enabled_startup: Option<usize>,
}

const GB: u64 = 1024 * 1024 * 1024;
/// More than this many programs at sign-in is worth a look.
pub const MANY_STARTUP: usize = 8;
/// A boot (to a usable desktop) slower than this is worth a look.
pub const SLOW_BOOT_MS: u64 = 60_000;
pub const LONG_UPTIME_DAYS: u64 = 7;
/// `EditionID`s of the Long-Term Servicing Channel (own support dates).
const LTSC_EDITIONS: &[&str] = &[
    "enterprises",
    "enterprisesn",
    "iotenterprises",
    "iotenterprisesk",
];

pub fn check(f: &Facts<'_>) -> Vec<Finding> {
    let mut out = Vec::new();
    let r = f.report;

    // Disk health from Windows' storage stack.
    let mut known = 0;
    for d in f.disks {
        match d.health {
            DiskHealth::Unhealthy => out.push(Finding::DiskUnhealthy {
                name: d.name.clone(),
            }),
            DiskHealth::Warning => out.push(Finding::DiskWarning {
                name: d.name.clone(),
            }),
            DiskHealth::Healthy => known += 1,
            DiskHealth::Unknown => {}
        }
    }
    if known > 0 && !out.iter().any(|x| x.severity() <= Severity::Warning) {
        out.push(Finding::DisksHealthy { count: known });
    }

    // Free space on the Windows drive.
    if let Some(d) = &r.hardware.system_disk
        && d.total > 0
    {
        let pct = d.available as f64 * 100.0 / d.total as f64;
        if pct < 5.0 || d.available < 5 * GB {
            out.push(Finding::LowSpace {
                free: d.available,
                total: d.total,
                severe: true,
            });
        } else if pct < 10.0 || d.available < 15 * GB {
            out.push(Finding::LowSpace {
                free: d.available,
                total: d.total,
                severe: false,
            });
        } else {
            out.push(Finding::SpaceOk { free: d.available });
        }
        if d.kind == DiskType::Hdd {
            out.push(Finding::Hdd);
        }
    }

    if let Ok(b) = &r.snapshot.boot
        && b.total_ms > SLOW_BOOT_MS
    {
        out.push(Finding::SlowBoot { ms: b.total_ms });
    }
    if let Some(n) = f.enabled_startup
        && n > MANY_STARTUP
    {
        out.push(Finding::ManyStartup { count: n });
    }

    let days = r.snapshot.uptime_secs / 86_400;
    if days >= LONG_UPTIME_DAYS {
        out.push(Finding::LongUptime { days });
    }

    let on_battery = r.hardware.power.is_some_and(|p| p.on_battery());
    if f.active_scheme == Some(Guid::POWER_SAVER) && !on_battery {
        out.push(Finding::PowerSaver);
    }

    // Windows 10 reached end of support on 14 October 2025 (LTSC editions
    // have their own, longer lifecycle).
    if let Some(os) = &r.os
        && !os.is_windows11()
        && !LTSC_EDITIONS.contains(&os.edition_id.to_ascii_lowercase().as_str())
    {
        out.push(Finding::Windows10EndOfSupport);
    }

    out.sort_by_key(Finding::severity);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{DiskInfo, HardwareInfo, Recommendation, Snapshot};
    use crate::os::{Edition, OsInfo};
    use crate::profiles::ProfileId;

    fn report(free_gb: u64, kind: DiskType, uptime_days: u64, build: u32) -> SystemReport {
        SystemReport {
            top_processes: Vec::new(),
            boot_history: Vec::new(),
            os: Some(OsInfo::sample(build, Edition::Pro)),
            hardware: HardwareInfo {
                cpu_name: String::new(),
                physical_cores: Some(4),
                logical_cores: 8,
                ram_total: 8 * GB,
                system_disk: Some(DiskInfo {
                    mount: "C:\\".into(),
                    kind,
                    total: 250 * GB,
                    available: free_gb * GB,
                }),
                gpus: Vec::new(),
                power: None,
            },
            snapshot: Snapshot {
                taken_at: 0,
                uptime_secs: uptime_days * 86_400,
                ram_used: 0,
                self_memory: 0,
                ram_total: 8 * GB,
                cpu_percent: 0.0,
                process_count: 0,
                running_services: None,
                startup_items: None,
                boot: Err(crate::metrics::BootTimeUnavailable::NoEvent),
            },
            recommendation: Recommendation {
                profile: ProfileId::Balanced,
                reasons: Vec::new(),
            },
        }
    }

    #[test]
    fn healthy_machine_reports_good_things_only() {
        let r = report(80, DiskType::Ssd, 1, 22631);
        let disks = [PhysicalDisk {
            name: "SSD".into(),
            health: DiskHealth::Healthy,
            ssd: Some(true),
        }];
        let f = check(&Facts {
            report: &r,
            disks: &disks,
            active_scheme: Some(Guid::BALANCED),
            enabled_startup: Some(3),
        });
        assert!(f.iter().all(|x| x.severity() == Severity::Good), "{f:?}");
    }

    #[test]
    fn problems_come_first_with_actions() {
        let r = report(4, DiskType::Hdd, 12, 19045);
        let disks = [PhysicalDisk {
            name: "HDD".into(),
            health: DiskHealth::Warning,
            ssd: Some(false),
        }];
        let f = check(&Facts {
            report: &r,
            disks: &disks,
            active_scheme: Some(Guid::POWER_SAVER),
            enabled_startup: Some(11),
        });
        assert_eq!(f[0].severity(), Severity::Problem);
        assert!(matches!(f[0], Finding::LowSpace { severe: true, .. }));
        assert_eq!(f[0].action(), Action::Cleanup);
        for expected in [
            Finding::Hdd,
            Finding::LongUptime { days: 12 },
            Finding::PowerSaver,
            Finding::ManyStartup { count: 11 },
            Finding::Windows10EndOfSupport,
            Finding::DiskWarning { name: "HDD".into() },
        ] {
            assert!(f.contains(&expected), "missing {expected:?} in {f:?}");
        }
        assert!(!f.iter().any(|x| matches!(x, Finding::DisksHealthy { .. })));
    }
}
