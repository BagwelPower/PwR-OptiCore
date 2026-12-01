//! Startup manager: programs started at logon from the Run keys and the
//! Startup folders.
//!
//! Items are disabled the way Task Manager does it: by writing a flag into
//! `...\Explorer\StartupApproved\{Run,Run32,StartupFolder}`, never by deleting
//! the Run value or the shortcut. Task Manager therefore shows the same state
//! and everything can be undone.
//!
//! The StartupApproved value format is **not documented by Microsoft**. What
//! is known from Task Manager's behaviour (see docs/TWEAKS.md):
//! a 12-byte REG_BINARY whose first byte is `0x02` when enabled and `0x03`
//! when disabled; Windows itself also writes `0x06`/`0x07`. We treat an odd
//! first byte as "disabled", and when disabling we write `03 00 00 00`
//! followed by the current time as a FILETIME (what Task Manager is observed
//! to store); when enabling, `02` followed by zeros.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::journal::{Journal, JournalError};
use crate::sys::System;
use crate::sys::registry::{Hive, RegKey, RegValue};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupSource {
    /// `HKCU\...\Run`
    UserRun,
    /// `HKLM\...\Run`
    MachineRun,
    /// `HKLM\SOFTWARE\WOW6432Node\...\Run` (32-bit programs)
    MachineRun32,
    /// The user's Startup folder.
    UserFolder,
    /// The all-users Startup folder.
    CommonFolder,
}

impl StartupSource {
    pub const ALL: [StartupSource; 5] = [
        StartupSource::UserRun,
        StartupSource::MachineRun,
        StartupSource::MachineRun32,
        StartupSource::UserFolder,
        StartupSource::CommonFolder,
    ];

    fn hive(self) -> Hive {
        match self {
            StartupSource::UserRun | StartupSource::UserFolder => Hive::CurrentUser,
            _ => Hive::LocalMachine,
        }
    }

    pub fn run_key(self) -> Option<RegKey> {
        match self {
            StartupSource::UserRun => Some(RegKey::hkcu(RUN)),
            StartupSource::MachineRun => Some(RegKey::hklm(RUN)),
            StartupSource::MachineRun32 => Some(RegKey::hklm(RUN32)),
            _ => None,
        }
    }

    /// Where Task Manager keeps the enabled/disabled flag for this source.
    pub fn approved_key(self) -> RegKey {
        let sub = match self {
            StartupSource::UserRun | StartupSource::MachineRun => "Run",
            StartupSource::MachineRun32 => "Run32",
            StartupSource::UserFolder | StartupSource::CommonFolder => "StartupFolder",
        };
        RegKey::new(self.hive(), format!(r"{APPROVED}\{sub}"))
    }

    pub fn name_key(self) -> &'static str {
        match self {
            StartupSource::UserRun => "startup.source.user_run",
            StartupSource::MachineRun => "startup.source.machine_run",
            StartupSource::MachineRun32 => "startup.source.machine_run32",
            StartupSource::UserFolder => "startup.source.user_folder",
            StartupSource::CommonFolder => "startup.source.common_folder",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Impact {
    /// Windows recorded that this program slowed down a boot
    /// (Diagnostics-Performance event 101).
    Measured { total_ms: u64, degradation_ms: u64 },
    /// No measurement available. We do not guess.
    NotMeasured,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupItem {
    /// Stable id, also used as the journal tweak id.
    pub id: String,
    pub source: StartupSource,
    /// Run value name, or file name in the Startup folder.
    pub name: String,
    /// Run command line, or the path of the file in the Startup folder.
    pub command: String,
    /// The program that is started, if it could be determined.
    pub target: Option<PathBuf>,
    pub publisher: Option<String>,
    pub enabled: bool,
    pub impact: Impact,
    /// Part of Windows security (PROJE.md §4.7): shown, never changed.
    pub protected: bool,
}

/// Executables that belong to Windows security and must not be disabled.
const PROTECTED_EXES: [&str; 2] = ["securityhealthsystray.exe", "msascuil.exe"];

fn exe_name(target: Option<&Path>) -> Option<String> {
    // Split on both separators so this also works for Windows paths in
    // tests on other platforms.
    target
        .map(|t| {
            t.to_string_lossy()
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_lowercase()
        })
        .filter(|e| !e.is_empty())
}

/// Startup folder locations (from Known Folders on Windows).
#[derive(Debug, Clone)]
pub struct StartupFolders {
    pub user: Option<PathBuf>,
    pub common: Option<PathBuf>,
}

impl StartupFolders {
    pub fn detect() -> Self {
        use crate::sys::known_folders::{KnownFolder, get};
        Self {
            user: get(KnownFolder::Startup).ok(),
            common: get(KnownFolder::CommonStartup).ok(),
        }
    }
}

/// One "app slowed down the boot" record (event 101).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlowStartRecord {
    /// Executable file name, e.g. `OneDrive.exe`.
    pub exe: String,
    pub total_ms: u64,
    pub degradation_ms: u64,
}

/// Reads up to `max` recent event-101 records. Errors mean "no data".
pub fn slow_start_records(max: usize) -> Vec<SlowStartRecord> {
    crate::sys::eventlog::latest_events_xml(crate::sys::eventlog::BOOT_PERF_CHANNEL, 101, max)
        .unwrap_or_default()
        .iter()
        .filter_map(|x| parse_slow_start(x))
        .collect()
}

pub fn parse_slow_start(xml: &str) -> Option<SlowStartRecord> {
    let field = |name: &str| crate::metrics::event_data_field(xml, name);
    Some(SlowStartRecord {
        exe: field("Name")?.to_owned(),
        total_ms: field("TotalTime")?.parse().ok()?,
        degradation_ms: field("DegradationTime")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
    })
}

/// Is a StartupApproved value "disabled"?
pub fn is_disabled_flag(value: Option<&RegValue>) -> bool {
    match value {
        Some(RegValue::Binary(b)) => b.first().is_some_and(|f| f & 1 == 1),
        _ => false,
    }
}

fn flag_value(enabled: bool, now: SystemTime) -> RegValue {
    let mut v = vec![if enabled { 0x02 } else { 0x03 }, 0, 0, 0];
    if enabled {
        v.extend_from_slice(&[0; 8]);
    } else {
        // FILETIME: 100 ns intervals since 1601-01-01.
        let secs = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() / 100);
        let ft = (secs + 116_444_736_000_000_000) as u64;
        v.extend_from_slice(&ft.to_le_bytes());
    }
    RegValue::Binary(v)
}

/// Stable id from source + name (FNV-1a, so it does not change between runs
/// or Rust versions).
pub fn item_id(source: StartupSource, name: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{source:?}\0{}", name.to_lowercase()).bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("startup.{h:016x}")
}

/// Extracts the executable from a Run command line.
pub fn command_target(command: &str) -> Option<PathBuf> {
    let cmd = expand_env(command.trim());
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.find('"').map(|end| PathBuf::from(&rest[..end]));
    }
    // Unquoted: the shortest prefix ending in .exe (paths may contain spaces).
    let lower = cmd.to_lowercase();
    if let Some(i) = lower.find(".exe") {
        return Some(PathBuf::from(&cmd[..i + 4]));
    }
    cmd.split_whitespace().next().map(PathBuf::from)
}

/// Expands `%VAR%` for display and publisher lookup only.
fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let var = &after[..end];
                match std::env::var(var) {
                    Ok(v) if !var.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(var);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn impact_for(target: Option<&Path>, records: &[SlowStartRecord]) -> Impact {
    let Some(exe) = exe_name(target) else {
        return Impact::NotMeasured;
    };
    records
        .iter()
        .filter(|r| r.exe.to_lowercase() == exe)
        .max_by_key(|r| r.total_ms)
        .map_or(Impact::NotMeasured, |r| Impact::Measured {
            total_ms: r.total_ms,
            degradation_ms: r.degradation_ms,
        })
}

/// Lists all startup items with their enabled state.
pub fn scan(sys: &System, folders: &StartupFolders, slow: &[SlowStartRecord]) -> Vec<StartupItem> {
    let mut items = Vec::new();
    for source in StartupSource::ALL {
        let approved = sys
            .registry
            .list_values(&source.approved_key())
            .unwrap_or_default();
        let flag_for = |name: &str| {
            approved
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.clone())
        };

        let mut push = |name: String, command: String, target: Option<PathBuf>| {
            let publisher = target
                .as_deref()
                .and_then(crate::sys::shell::file_publisher);
            let impact = impact_for(target.as_deref(), slow);
            let protected =
                exe_name(target.as_deref()).is_some_and(|e| PROTECTED_EXES.contains(&e.as_str()));
            items.push(StartupItem {
                protected,
                id: item_id(source, &name),
                source,
                enabled: !is_disabled_flag(flag_for(&name).as_ref()),
                name,
                command,
                target,
                publisher,
                impact,
            });
        };

        if let Some(run) = source.run_key() {
            match sys.registry.list_values(&run) {
                Ok(values) => {
                    for (name, value) in values {
                        // The unnamed default value is not a startup entry.
                        if name.is_empty() {
                            continue;
                        }
                        let command = value.as_str().unwrap_or_default().to_owned();
                        let target = command_target(&command);
                        push(name, command, target);
                    }
                }
                Err(e) => tracing::warn!(key = %run, error = %e, "cannot read Run key"),
            }
        } else {
            let dir = match source {
                StartupSource::UserFolder => folders.user.as_ref(),
                _ => folders.common.as_ref(),
            };
            let Some(dir) = dir else { continue };
            let Ok(read) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = read
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| !n.to_string_lossy().eq_ignore_ascii_case("desktop.ini"))
                })
                .collect();
            files.sort();
            for path in files {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let is_lnk = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
                let target = if is_lnk {
                    crate::sys::shell::shortcut_target(&path)
                } else {
                    Some(path.clone())
                };
                push(name, path.display().to_string(), target);
            }
        }
    }
    items
}

/// Enables or disables `item` through the journal.
///
/// If the item's current state was produced by us, that journal entry is
/// undone (so the original StartupApproved value comes back exactly);
/// otherwise a new entry records the change.
pub fn set_enabled(journal: &mut Journal, item: &StartupItem, enabled: bool) -> Result<()> {
    if item.protected {
        return Err(JournalError::Protected(item.name.clone()).into());
    }
    if journal.applied_entry(&item.id).is_some() {
        let report = journal.revert_tweak(&item.id)?;
        if !report.is_complete() {
            return Err(JournalError::IncompleteRevert(item.name.clone()).into());
        }
    }
    let key = item.source.approved_key();
    let current = journal.system().registry.get_value(&key, &item.name)?;
    if is_disabled_flag(current.as_ref()) == !enabled {
        return Ok(());
    }
    let value = flag_value(enabled, SystemTime::now());
    journal.apply_labeled(&item.id, Some(item.name.clone()), |tx| {
        tx.set_registry(&key, &item.name, value)
    })?;
    tracing::info!(item = %item.name, source = ?item.source, enabled, "startup item changed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::mock::MockSystem;

    fn temp_dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("opticore-startup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn command_parsing() {
        assert_eq!(
            command_target(r#""C:\Program Files\App\app.exe" --min"#),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            command_target(r"C:\Program Files\App\app.exe /background"),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            command_target("rundll32.exe x.dll,Run"),
            Some(PathBuf::from("rundll32.exe"))
        );
        assert_eq!(command_target(""), None);
    }

    #[test]
    fn flags() {
        assert!(!is_disabled_flag(None));
        assert!(!is_disabled_flag(Some(&RegValue::Binary(vec![2; 12]))));
        assert!(is_disabled_flag(Some(&RegValue::Binary(vec![3, 0, 0, 0]))));
        assert!(is_disabled_flag(Some(&RegValue::Binary(vec![7]))));
        assert!(!is_disabled_flag(Some(&RegValue::Binary(vec![6]))));
        let v = flag_value(false, SystemTime::now());
        assert!(
            matches!(&v, RegValue::Binary(b) if b.len() == 12 && b[0] == 3 && b[4..] != [0; 8])
        );
        assert_eq!(
            flag_value(true, SystemTime::now()),
            RegValue::Binary(vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn ids_are_stable_and_valid() {
        let a = item_id(StartupSource::UserRun, "OneDrive");
        assert_eq!(a, item_id(StartupSource::UserRun, "onedrive"));
        assert_ne!(a, item_id(StartupSource::MachineRun, "OneDrive"));
        assert!(crate::tweak::is_valid_id(&a));
    }

    fn machine() -> MockSystem {
        MockSystem::new()
            .with_value(
                &RegKey::hkcu(RUN),
                "OneDrive",
                RegValue::String(r#""C:\Users\u\OneDrive.exe" /background"#.into()),
            )
            .with_value(
                &RegKey::hklm(RUN),
                "SecurityHealth",
                RegValue::ExpandString(r"%windir%\system32\SecurityHealthSystray.exe".into()),
            )
            .with_value(
                &StartupSource::MachineRun.approved_key(),
                "SecurityHealth",
                RegValue::Binary(vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]),
            )
    }

    #[test]
    fn scan_finds_registry_and_folder_items() {
        let m = machine();
        let user = temp_dir("user");
        std::fs::write(user.join("Tool.lnk"), b"").unwrap();
        std::fs::write(user.join("desktop.ini"), b"").unwrap();
        let folders = StartupFolders {
            user: Some(user.clone()),
            common: None,
        };
        let slow = vec![SlowStartRecord {
            exe: "onedrive.EXE".into(),
            total_ms: 4000,
            degradation_ms: 1500,
        }];
        let items = scan(&System::mock(&m), &folders, &slow);
        assert_eq!(items.len(), 3);
        let one = items.iter().find(|i| i.name == "OneDrive").unwrap();
        assert!(one.enabled);
        assert_eq!(
            one.impact,
            Impact::Measured {
                total_ms: 4000,
                degradation_ms: 1500
            }
        );
        let sec = items.iter().find(|i| i.name == "SecurityHealth").unwrap();
        assert!(!sec.enabled);
        assert!(sec.protected);
        assert!(!one.protected);
        assert_eq!(sec.impact, Impact::NotMeasured);
        let tool = items.iter().find(|i| i.name == "Tool.lnk").unwrap();
        assert_eq!(tool.source, StartupSource::UserFolder);
        std::fs::remove_dir_all(&user).unwrap();
    }

    #[test]
    fn disable_then_enable_restores_original_and_never_touches_run_key() {
        let m = machine();
        let sys = System::mock(&m);
        let dir = temp_dir("journal");
        let mut j = Journal::open(&dir, sys.clone()).unwrap();
        let folders = StartupFolders {
            user: None,
            common: None,
        };

        let one = scan(&sys, &folders, &[])
            .into_iter()
            .find(|i| i.name == "OneDrive")
            .unwrap();
        set_enabled(&mut j, &one, false).unwrap();
        let after = scan(&sys, &folders, &[])
            .into_iter()
            .find(|i| i.name == "OneDrive")
            .unwrap();
        assert!(!after.enabled);
        assert_eq!(
            j.applied_entry(&one.id).unwrap().label.as_deref(),
            Some("OneDrive")
        );

        set_enabled(&mut j, &after, true).unwrap();
        let back = scan(&sys, &folders, &[])
            .into_iter()
            .find(|i| i.name == "OneDrive")
            .unwrap();
        assert!(back.enabled);
        // The approved value did not exist before: it is gone again.
        assert_eq!(
            sys.registry
                .get_value(&StartupSource::UserRun.approved_key(), "OneDrive")
                .unwrap(),
            None
        );
        // The Run value itself was never modified.
        assert!(m.log().iter().all(|l| !l.contains(r"CurrentVersion\Run\")));

        // Windows security items are refused.
        let sec = scan(&sys, &folders, &[])
            .into_iter()
            .find(|i| i.name == "SecurityHealth")
            .unwrap();
        assert!(set_enabled(&mut j, &sec, true).is_err());

        // Enabling an item disabled by someone else (Task Manager) records a
        // new entry; undoing it brings the disabled flag back byte for byte.
        let flag = RegValue::Binary(vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
        m.insert_value(
            &RegKey::hklm(RUN),
            "Vendor",
            RegValue::String(r"C:\v\vendor.exe".into()),
        );
        m.insert_value(
            &StartupSource::MachineRun.approved_key(),
            "Vendor",
            flag.clone(),
        );
        let vendor = scan(&sys, &folders, &[])
            .into_iter()
            .find(|i| i.name == "Vendor")
            .unwrap();
        assert!(!vendor.enabled);
        set_enabled(&mut j, &vendor, true).unwrap();
        assert!(
            scan(&sys, &folders, &[])
                .iter()
                .any(|i| i.name == "Vendor" && i.enabled)
        );
        j.revert_tweak(&vendor.id).unwrap();
        assert_eq!(
            sys.registry
                .get_value(&StartupSource::MachineRun.approved_key(), "Vendor")
                .unwrap(),
            Some(flag)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn slow_start_event_parsing() {
        let xml = "<Event><EventData><Data Name='TotalTime'>6125</Data><Data Name='DegradationTime'>3625</Data><Data Name='Name'>StartMenuExperienceHost.exe</Data></EventData></Event>";
        assert_eq!(
            parse_slow_start(xml),
            Some(SlowStartRecord {
                exe: "StartMenuExperienceHost.exe".into(),
                total_ms: 6125,
                degradation_ms: 3625
            })
        );
    }
}
