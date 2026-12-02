//! System analysis: hardware, current resource use, boot time and the
//! recommended profile. Also the snapshot used by the before/after report.
//!
//! Collection takes about a second (CPU usage needs two samples), so it must
//! run off the UI thread.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::battery::{self, PowerSource};
use crate::sys::eventlog;

/// Boot performance event: "Windows has started up".
pub const BOOT_EVENT_ID: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskType {
    Ssd,
    Hdd,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskInfo {
    pub mount: String,
    pub kind: DiskType,
    pub total: u64,
    pub available: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    /// Dedicated video memory, if reported.
    pub memory: Option<u64>,
}

impl GpuInfo {
    /// Discrete card (or one with substantial dedicated memory). Integrated
    /// GPUs usually report well under 2 GB of dedicated memory.
    pub fn is_dedicated(&self) -> bool {
        const MIN: u64 = 2 * 1024 * 1024 * 1024;
        !self.name.contains("Microsoft Basic") && self.memory.is_some_and(|m| m >= MIN)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub cpu_name: String,
    pub physical_cores: Option<usize>,
    pub logical_cores: usize,
    pub ram_total: u64,
    pub system_disk: Option<DiskInfo>,
    pub gpus: Vec<GpuInfo>,
    pub power: Option<PowerSource>,
}

/// Why the boot time could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "reason", content = "detail")]
pub enum BootTimeUnavailable {
    /// The channel exists but has no event 100 (e.g. it was cleared, or the
    /// diagnostics were disabled).
    NoEvent,
    /// The channel could not be read.
    ChannelError(String),
    /// The event did not contain a BootTime field.
    Unparsable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootTime {
    /// Total boot duration reported by Windows (BootTime), ms.
    pub total_ms: u64,
    /// Until the logon screen / desktop appeared (MainPathBootTime), ms.
    pub main_path_ms: Option<u64>,
    /// Time after the desktop until the system was idle (BootPostBootTime), ms.
    pub post_boot_ms: Option<u64>,
    /// When the event was logged (ISO-8601 from the event).
    pub logged_at: Option<String>,
}

/// The numbers compared in the before/after report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Unix seconds.
    pub taken_at: u64,
    /// Seconds since Windows started (so we know if a reboot happened).
    pub uptime_secs: u64,
    /// Memory in use by the whole system, minus this application itself, so
    /// that before/after figures are not skewed by the measuring tool.
    pub ram_used: u64,
    /// This application's own working set at the time of measuring.
    #[serde(default)]
    pub self_memory: u64,
    pub ram_total: u64,
    pub cpu_percent: f32,
    pub process_count: usize,
    pub running_services: Option<usize>,
    pub startup_items: Option<usize>,
    pub boot: Result<BootTime, BootTimeUnavailable>,
}

/// Memory of all processes with the same executable name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessGroup {
    /// Executable name, e.g. `chrome.exe`.
    pub name: String,
    /// Sum of the working sets.
    pub memory: u64,
    /// Number of processes.
    pub count: usize,
}

/// Groups processes by name and returns the `n` largest by memory.
pub fn top_groups(procs: impl IntoIterator<Item = (String, u64)>, n: usize) -> Vec<ProcessGroup> {
    let mut map: std::collections::HashMap<String, ProcessGroup> = std::collections::HashMap::new();
    for (name, mem) in procs {
        let key = name.to_lowercase();
        let g = map.entry(key).or_insert_with(|| ProcessGroup {
            name: name.clone(),
            memory: 0,
            count: 0,
        });
        g.memory += mem;
        g.count += 1;
    }
    let mut v: Vec<ProcessGroup> = map.into_values().collect();
    v.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    v.truncate(n);
    v
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recommendation {
    pub profile: ProfileId,
    /// Translation keys explaining the choice.
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemReport {
    /// Programs using the most memory (this application excluded).
    #[serde(default)]
    pub top_processes: Vec<ProcessGroup>,
    /// Recent boots, newest first (for the trend on the Overview page).
    #[serde(default)]
    pub boot_history: Vec<BootTime>,
    pub os: Option<OsInfo>,
    pub hardware: HardwareInfo,
    pub snapshot: Snapshot,
    pub recommendation: Recommendation,
}

/// Recommends a profile from the hardware. Transparent rules:
/// * low-end if RAM < 8 GB, or the system disk is an HDD, or ≤ 4 logical CPUs;
/// * gaming if not low-end and a dedicated GPU is present;
/// * balanced otherwise.
///
/// Privacy is a preference, never inferred from hardware.
pub fn recommend(hw: &HardwareInfo) -> Recommendation {
    const EIGHT_GB: u64 = 8 * 1024 * 1024 * 1024;
    // Physical RAM is reported slightly below the nominal size (reserved
    // memory), so "8 GB" machines are treated as 8 GB.
    let low_ram = hw.ram_total < EIGHT_GB - 512 * 1024 * 1024;
    let hdd = hw
        .system_disk
        .as_ref()
        .is_some_and(|d| d.kind == DiskType::Hdd);
    let few_cores = hw.logical_cores <= 4;
    let mut reasons = Vec::new();
    if low_ram {
        reasons.push("rec.low_ram".to_owned());
    }
    if hdd {
        reasons.push("rec.hdd".to_owned());
    }
    if few_cores {
        reasons.push("rec.few_cores".to_owned());
    }
    if !reasons.is_empty() {
        return Recommendation {
            profile: ProfileId::LowEnd,
            reasons,
        };
    }
    if hw.gpus.iter().any(GpuInfo::is_dedicated) {
        return Recommendation {
            profile: ProfileId::Gaming,
            reasons: vec!["rec.dedicated_gpu".to_owned()],
        };
    }
    Recommendation {
        profile: ProfileId::Balanced,
        reasons: vec!["rec.balanced".to_owned()],
    }
}

/// Extracts the boot durations from the XML of event 100.
pub fn parse_boot_event(xml: &str) -> Result<BootTime, BootTimeUnavailable> {
    let total_ms = event_data_field(xml, "BootTime")
        .and_then(|v| v.parse().ok())
        .ok_or(BootTimeUnavailable::Unparsable)?;
    Ok(BootTime {
        total_ms,
        main_path_ms: event_data_field(xml, "MainPathBootTime").and_then(|v| v.parse().ok()),
        post_boot_ms: event_data_field(xml, "BootPostBootTime").and_then(|v| v.parse().ok()),
        logged_at: attribute(xml, "TimeCreated", "SystemTime"),
    })
}

/// Value of `<Data Name='name'>value</Data>` (either quote style).
pub fn event_data_field<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    for q in ['\'', '"'] {
        let open = format!("<Data Name={q}{name}{q}>");
        if let Some(start) = xml.find(&open) {
            let rest = &xml[start + open.len()..];
            return rest.find("</Data>").map(|end| rest[..end].trim());
        }
    }
    None
}

fn attribute(xml: &str, element: &str, attr: &str) -> Option<String> {
    let start = xml.find(&format!("<{element} "))?;
    let tag = &xml[start..start + xml[start..].find('>')?];
    for q in ['\'', '"'] {
        let key = format!("{attr}={q}");
        if let Some(i) = tag.find(&key) {
            let rest = &tag[i + key.len()..];
            return rest.find(q).map(|end| rest[..end].to_owned());
        }
    }
    None
}

/// Up to `max` recent boots, newest first (empty if unavailable).
pub fn boot_history(max: usize) -> Vec<BootTime> {
    eventlog::latest_events_xml(eventlog::BOOT_PERF_CHANNEL, BOOT_EVENT_ID, max)
        .unwrap_or_default()
        .iter()
        .filter_map(|x| parse_boot_event(x).ok())
        .collect()
}

pub fn read_boot_time() -> Result<BootTime, BootTimeUnavailable> {
    match eventlog::latest_event_xml(eventlog::BOOT_PERF_CHANNEL, BOOT_EVENT_ID) {
        Ok(Some(xml)) => parse_boot_event(&xml),
        Ok(None) => Err(BootTimeUnavailable::NoEvent),
        Err(e) => Err(BootTimeUnavailable::ChannelError(e.to_string())),
    }
}

/// Hardware and live numbers via `sysinfo`, plus the Windows-specific parts.
pub fn collect(sys: &System, os: Option<OsInfo>, startup_items: Option<usize>) -> SystemReport {
    use sysinfo::{Disks, Gpus, ProcessesToUpdate};

    let mut s = sysinfo::System::new().ok();
    if let Some(s) = s.as_mut() {
        s.refresh_memory();
        s.refresh_cpu_all();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(500)));
        s.refresh_cpu_usage();
        s.refresh_processes(ProcessesToUpdate::All, true);
    }

    let system_drive = system_drive();
    let system_disk = Disks::new_with_refreshed_list().ok().and_then(|disks| {
        (&disks)
            .into_iter()
            .find(|d| {
                let m = d.mount_point().to_string_lossy().to_lowercase();
                m.trim_end_matches(['\\', '/'])
                    == system_drive.to_lowercase().trim_end_matches(['\\', '/'])
            })
            .map(|d| DiskInfo {
                mount: d.mount_point().display().to_string(),
                kind: match d.kind() {
                    sysinfo::DiskKind::SSD => DiskType::Ssd,
                    sysinfo::DiskKind::HDD => DiskType::Hdd,
                    sysinfo::DiskKind::Unknown(_) => DiskType::Unknown,
                },
                total: d.total_space(),
                available: d.available_space(),
            })
    });

    let gpus = Gpus::new_with_refreshed_list()
        .map(|g| {
            g.iter()
                .filter_map(|gpu| {
                    let name = gpu.model()?.trim().to_owned();
                    (!name.is_empty()).then_some(GpuInfo {
                        name,
                        memory: gpu.total_memory(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let self_memory = s
        .as_ref()
        .and_then(|s| {
            sysinfo::get_current_pid()
                .ok()
                .and_then(|pid| s.process(pid))
        })
        .map_or(0, |p| p.memory());
    let (cpu_name, logical, ram_total, ram_used, cpu_percent, processes, uptime) = match &s {
        Some(s) => (
            s.cpus()
                .first()
                .map(|c| c.brand().trim().to_owned())
                .unwrap_or_default(),
            s.cpus().len(),
            s.total_memory(),
            s.used_memory().saturating_sub(self_memory),
            s.global_cpu_usage(),
            s.processes().len(),
            sysinfo::System::uptime().unwrap_or(0),
        ),
        None => (String::new(), 0, 0, 0, 0.0, 0, 0),
    };

    let hardware = HardwareInfo {
        cpu_name,
        physical_cores: sysinfo::System::physical_core_count().ok(),
        logical_cores: logical,
        ram_total,
        system_disk,
        gpus,
        power: battery::power_source(),
    };

    let running_services = sys
        .services
        .running_count()
        .map_err(|e| tracing::warn!(error = %e, "cannot count services"))
        .ok();

    let snapshot = Snapshot {
        taken_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        uptime_secs: uptime,
        ram_used,
        self_memory,
        ram_total,
        cpu_percent,
        process_count: processes,
        running_services,
        startup_items,
        boot: read_boot_time(),
    };
    let recommendation = recommend(&hardware);
    tracing::info!(?hardware, ?snapshot, ?recommendation, "system analysed");
    let own_pid = sysinfo::get_current_pid().ok();
    let top_processes = s
        .as_ref()
        .map(|s| {
            top_groups(
                s.processes()
                    .iter()
                    .filter(|(pid, _)| Some(**pid) != own_pid)
                    // On Linux sysinfo also lists threads; count processes only.
                    .filter(|(_, p)| p.thread_kind().is_none())
                    .map(|(_, p)| (p.name().to_string_lossy().into_owned(), p.memory())),
                8,
            )
        })
        .unwrap_or_default();
    let report = SystemReport {
        top_processes,
        boot_history: boot_history(10),
        os,
        hardware,
        snapshot,
        recommendation,
    };
    #[cfg(not(windows))]
    let report = demo_report(report);
    report
}

/// Development only (never on Windows): with `OPTICORE_DEMO_HARDWARE` set,
/// typical laptop numbers replace the host's, for screenshots of the UI.
#[cfg(not(windows))]
fn demo_report(mut r: SystemReport) -> SystemReport {
    if std::env::var_os("OPTICORE_DEMO_HARDWARE").is_none() {
        return r;
    }
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * MB;
    r.hardware = HardwareInfo {
        cpu_name: "Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz".into(),
        physical_cores: Some(4),
        logical_cores: 8,
        ram_total: 8 * GB,
        system_disk: Some(DiskInfo {
            mount: "C:\\".into(),
            kind: DiskType::Ssd,
            total: 238 * GB,
            available: 61 * GB,
        }),
        gpus: vec![GpuInfo {
            name: "Intel(R) UHD Graphics 620".into(),
            memory: Some(128 * MB),
        }],
        power: Some(PowerSource {
            has_battery: true,
            on_ac: Some(true),
            battery_percent: Some(76),
        }),
    };
    r.snapshot.ram_total = 8 * GB;
    r.snapshot.ram_used = 4 * GB + 300 * MB;
    r.snapshot.self_memory = 24 * MB;
    r.snapshot.cpu_percent = 6.4;
    r.snapshot.process_count = 187;
    r.top_processes = [
        ("chrome.exe", 1210, 14),
        ("Discord.exe", 412, 6),
        ("Spotify.exe", 268, 5),
        ("MsMpEng.exe", 205, 1),
        ("explorer.exe", 132, 1),
        ("OneDrive.exe", 96, 1),
        ("SearchHost.exe", 84, 1),
        ("dwm.exe", 71, 1),
    ]
    .into_iter()
    .map(|(name, mb, count)| ProcessGroup {
        name: name.into(),
        memory: mb * MB,
        count,
    })
    .collect();
    r.recommendation = recommend(&r.hardware);
    r
}

fn system_drive() -> String {
    #[cfg(windows)]
    {
        std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
    }
    #[cfg(not(windows))]
    {
        "/".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    fn hw(ram_gb: u64, disk: DiskType, cores: usize, gpu_mem: Option<u64>) -> HardwareInfo {
        HardwareInfo {
            cpu_name: "CPU".into(),
            physical_cores: Some(cores / 2),
            logical_cores: cores,
            ram_total: ram_gb * GB,
            system_disk: Some(DiskInfo {
                mount: "C:\\".into(),
                kind: disk,
                total: 500 * GB,
                available: 100 * GB,
            }),
            gpus: gpu_mem
                .map(|m| GpuInfo {
                    name: "GPU".into(),
                    memory: Some(m),
                })
                .into_iter()
                .collect(),
            power: None,
        }
    }

    #[test]
    fn process_grouping() {
        let g = top_groups(
            vec![
                ("chrome.exe".to_owned(), 100),
                ("Chrome.exe".to_owned(), 50),
                ("code.exe".to_owned(), 120),
                ("tiny.exe".to_owned(), 1),
            ],
            2,
        );
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].memory, g[0].count), (150, 2));
        assert_eq!(g[1].name, "code.exe");
    }

    #[test]
    fn recommendations() {
        let r = recommend(&hw(4, DiskType::Ssd, 8, None));
        assert_eq!(r.profile, ProfileId::LowEnd);
        assert_eq!(r.reasons, vec!["rec.low_ram"]);

        let r = recommend(&hw(16, DiskType::Hdd, 4, Some(8 * GB)));
        assert_eq!(r.profile, ProfileId::LowEnd);
        assert_eq!(r.reasons, vec!["rec.hdd", "rec.few_cores"]);

        assert_eq!(
            recommend(&hw(16, DiskType::Ssd, 12, Some(8 * GB))).profile,
            ProfileId::Gaming
        );
        // Integrated graphics with 512 MB dedicated memory.
        assert_eq!(
            recommend(&hw(16, DiskType::Ssd, 12, Some(GB / 2))).profile,
            ProfileId::Balanced
        );
        // A nominal 8 GB machine reporting slightly less.
        let mut h = hw(8, DiskType::Ssd, 8, None);
        h.ram_total -= 200 * 1024 * 1024;
        assert_eq!(recommend(&h).profile, ProfileId::Balanced);
    }

    #[test]
    fn boot_event_parsing() {
        let xml = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Diagnostics-Performance'/><EventID>100</EventID><TimeCreated SystemTime='2026-11-30T08:12:01.5Z'/></System><EventData><Data Name='BootTsVersion'>2</Data><Data Name='BootTime'>45123</Data><Data Name='MainPathBootTime'>12001</Data><Data Name='BootPostBootTime'>33122</Data></EventData></Event>"#;
        let b = parse_boot_event(xml).unwrap();
        assert_eq!(b.total_ms, 45123);
        assert_eq!(b.main_path_ms, Some(12001));
        assert_eq!(b.post_boot_ms, Some(33122));
        assert_eq!(b.logged_at.as_deref(), Some("2026-11-30T08:12:01.5Z"));

        let dq = r#"<Event><System><TimeCreated SystemTime="x"/></System><EventData><Data Name="BootTime">10</Data></EventData></Event>"#;
        assert_eq!(parse_boot_event(dq).unwrap().total_ms, 10);
        assert_eq!(
            parse_boot_event("<Event/>"),
            Err(BootTimeUnavailable::Unparsable)
        );
    }

    #[test]
    fn collect_runs_on_this_machine() {
        let m = crate::sys::mock::MockSystem::new();
        let r = collect(&System::mock(&m), None, Some(3));
        assert!(r.hardware.ram_total > 0);
        assert!(r.snapshot.process_count > 0);
        assert_eq!(r.snapshot.startup_items, Some(3));
    }
}
