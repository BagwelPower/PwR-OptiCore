//! Programs that start in the background without appearing in Task
//! Manager's Startup tab: scheduled tasks and services installed by other
//! programs (updaters, helpers, "agents").
//!
//! Rules (see docs/TWEAKS.md "Background tasks and services"):
//! - Windows' own items are never listed: tasks under `\Microsoft` and
//!   services whose program lives in the Windows folder or whose publisher
//!   is Microsoft Windows.
//! - Security software and browser updaters are listed but cannot be
//!   changed (PROJE.md §4.7: nothing that weakens security).
//! - A task is turned off by disabling it; a service by setting its start
//!   type from Automatic to **Manual** (never Disabled), so the program can
//!   still start it when needed. Both go through the journal.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::Result;
use crate::journal::{Journal, JournalError};
use crate::startup::command_target;
use crate::sys::System;
use crate::sys::services::{ServiceConfig, StartType};
use crate::sys::tasks::TriggerKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Task,
    Service,
}

/// Why an item cannot be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    Security,
    BrowserUpdate,
}

impl Protection {
    pub fn reason_key(self) -> &'static str {
        match self {
            Protection::Security => "autostart.protected_security",
            Protection::BrowserUpdate => "autostart.protected_browser_update",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Stable id, also the journal tweak id.
    pub id: String,
    pub kind: Kind,
    /// Task path or service name (what is changed).
    pub key: String,
    /// What the user sees: task name or service display name.
    pub name: String,
    pub program: Option<PathBuf>,
    pub publisher: Option<String>,
    /// Task enabled / service starts automatically.
    pub enabled: bool,
    /// Service: running now. Tasks: false.
    pub running: bool,
    pub triggers: Vec<TriggerKind>,
    pub protected: Option<Protection>,
    /// Looks like an updater: turning it off stops automatic updates.
    pub updater: bool,
}

/// Publishers whose products are security software (lower-case fragments).
const SECURITY_VENDORS: &[&str] = &[
    "avast",
    "avg technologies",
    "avira",
    "bitdefender",
    "eset",
    "kaspersky",
    "mcafee",
    "norton",
    "gen digital",
    "nortonlifelock",
    "symantec",
    "sophos",
    "trend micro",
    "malwarebytes",
    "panda security",
    "f-secure",
    "withsecure",
    "g data",
    "webroot",
    "comodo",
    "emsisoft",
    "crowdstrike",
    "sentinelone",
    "zonealarm",
    "check point",
    "quick heal",
    "k7 computing",
    "bullguard",
    "totalav",
    "surfshark",
];

/// Program file names of browser updaters (security fixes for browsers).
const BROWSER_UPDATERS: &[&str] = &[
    "microsoftedgeupdate.exe",
    "googleupdate.exe",
    "maintenanceservice.exe", // Mozilla
    "braveupdate.exe",
    "opera_autoupdate.exe",
];

fn file_name(p: &std::path::Path) -> String {
    p.to_string_lossy()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

fn protection(
    name: &str,
    program: Option<&std::path::Path>,
    publisher: Option<&str>,
) -> Option<Protection> {
    let publisher = publisher.unwrap_or_default().to_lowercase();
    let name_l = name.to_lowercase();
    if SECURITY_VENDORS
        .iter()
        .any(|v| publisher.contains(v) || name_l.contains(v))
    {
        return Some(Protection::Security);
    }
    let exe = program.map(file_name).unwrap_or_default();
    let path_l = program
        .map(|p| p.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if BROWSER_UPDATERS.contains(&exe.as_str())
        || (path_l.contains("googleupdater") && exe == "updater.exe")
        || name_l.contains("microsoftedgeupdate")
        || name_l.contains("googleupdate")
    {
        return Some(Protection::BrowserUpdate);
    }
    None
}

fn is_updater(name: &str, program: Option<&std::path::Path>) -> bool {
    let n = name.to_lowercase();
    let exe = program.map(file_name).unwrap_or_default();
    n.contains("update") || exe.contains("update")
}

/// Stable id (FNV-1a of kind + key).
pub fn item_id(kind: Kind, key: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{kind:?}\0{}", key.to_lowercase()).bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    match kind {
        Kind::Task => format!("task.{h:016x}"),
        Kind::Service => format!("svc.{h:016x}"),
    }
}

fn windows_dir() -> String {
    std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .unwrap_or_else(|_| r"C:\Windows".into())
        .to_lowercase()
}

/// Lists third-party background tasks and services. `journaled` holds the
/// ids with an applied journal entry, so services we set to Manual stay
/// visible and can be turned back on.
pub fn scan(sys: &System, journaled: &HashSet<String>) -> Vec<Item> {
    let mut out = Vec::new();
    let win = windows_dir();
    let publisher_of =
        |p: &Option<PathBuf>| p.as_deref().and_then(crate::sys::shell::file_publisher);

    match sys.tasks.list_third_party() {
        Ok(tasks) => {
            for t in tasks {
                let program = t.program.as_deref().and_then(command_target);
                let publisher = publisher_of(&program);
                if publisher
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().starts_with("microsoft windows"))
                {
                    continue;
                }
                let name = t.path.rsplit('\\').next().unwrap_or(&t.path).to_owned();
                out.push(Item {
                    id: item_id(Kind::Task, &t.path),
                    kind: Kind::Task,
                    protected: protection(&name, program.as_deref(), publisher.as_deref()),
                    updater: is_updater(&name, program.as_deref()),
                    key: t.path,
                    name,
                    program,
                    publisher,
                    enabled: t.enabled,
                    running: false,
                    triggers: t.triggers,
                });
            }
        }
        Err(e) => tracing::warn!(error = %e, "cannot list scheduled tasks"),
    }

    match sys.services.list() {
        Ok(services) => {
            for s in services {
                let id = item_id(Kind::Service, &s.name);
                let auto = s.config.start_type == StartType::Automatic;
                if !auto && !journaled.contains(&id) {
                    continue;
                }
                let program = command_target(&s.binary);
                let in_windows = program
                    .as_ref()
                    .is_some_and(|p| p.to_string_lossy().to_lowercase().starts_with(&win))
                    || s.binary.to_lowercase().contains("svchost.exe");
                if in_windows || program.is_none() {
                    continue;
                }
                let publisher = publisher_of(&program);
                if publisher
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().starts_with("microsoft"))
                {
                    continue;
                }
                out.push(Item {
                    id,
                    kind: Kind::Service,
                    protected: protection(
                        &s.display_name,
                        program.as_deref(),
                        publisher.as_deref(),
                    )
                    .or_else(|| protection(&s.name, program.as_deref(), publisher.as_deref())),
                    updater: is_updater(&s.display_name, program.as_deref()),
                    key: s.name,
                    name: s.display_name,
                    program,
                    publisher,
                    enabled: auto,
                    running: s.running,
                    triggers: Vec::new(),
                });
            }
        }
        Err(e) => tracing::warn!(error = %e, "cannot list services"),
    }
    out.sort_by(|a, b| {
        (
            a.protected.is_some(),
            a.kind == Kind::Service,
            a.name.to_lowercase(),
        )
            .cmp(&(
                b.protected.is_some(),
                b.kind == Kind::Service,
                b.name.to_lowercase(),
            ))
    });
    out
}

/// Turns an item on or off through the journal. If its current state was
/// made by us, that entry is undone instead (the original comes back).
pub fn set_enabled(journal: &mut Journal, item: &Item, enabled: bool) -> Result<()> {
    if item.protected.is_some() {
        return Err(JournalError::Protected(item.name.clone()).into());
    }
    if journal.applied_entry(&item.id).is_some() {
        let report = journal.revert_tweak(&item.id)?;
        if !report.is_complete() {
            return Err(JournalError::IncompleteRevert(item.name.clone()).into());
        }
    }
    let label = Some(item.name.clone());
    match item.kind {
        Kind::Task => {
            let now = journal.system().tasks.is_enabled(&item.key)?;
            if now == Some(enabled) {
                return Ok(());
            }
            journal.apply_labeled(&item.id, label, |tx| {
                tx.set_task_enabled(&item.key, enabled)
            })?;
        }
        Kind::Service => {
            let Some(cfg) = journal.system().services.config(&item.key)? else {
                return Ok(());
            };
            let auto = cfg.start_type == StartType::Automatic;
            if auto == enabled {
                return Ok(());
            }
            let target = if enabled {
                ServiceConfig {
                    start_type: StartType::Automatic,
                    delayed_auto_start: false,
                }
            } else {
                ServiceConfig {
                    start_type: StartType::Manual,
                    delayed_auto_start: false,
                }
            };
            journal.apply_labeled(&item.id, label, |tx| {
                tx.set_service_config(&item.key, target)
            })?;
        }
    }
    tracing::info!(item = %item.name, kind = ?item.kind, enabled, "background item changed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::mock::MockSystem;
    use crate::sys::services::{ServiceBackend, ServiceState};
    use crate::sys::tasks::TaskBackend;

    fn machine() -> MockSystem {
        let auto = ServiceConfig {
            start_type: StartType::Automatic,
            delayed_auto_start: false,
        };
        MockSystem::new()
            .with_task_info(
                r"\Adobe Acrobat Update Task",
                true,
                Some(r"C:\Program Files (x86)\Common Files\Adobe\ARM\1.0\AdobeARM.exe"),
                &[TriggerKind::Logon, TriggerKind::Schedule],
            )
            .with_task_info(
                r"\MicrosoftEdgeUpdateTaskMachineCore",
                true,
                Some(r"C:\Program Files (x86)\Microsoft\EdgeUpdate\MicrosoftEdgeUpdate.exe"),
                &[TriggerKind::Logon],
            )
            .with_task_info(
                r"\Microsoft\Windows\Defrag\ScheduledDefrag",
                true,
                Some(r"%windir%\system32\defrag.exe"),
                &[TriggerKind::Schedule],
            )
            .with_service_info(
                "SomeVendorHelper",
                "Some Vendor Helper Service",
                r#""C:\Program Files\Vendor\helper.exe" -service"#,
                auto,
                ServiceState::Running,
            )
            .with_service_info(
                "AvastSvc",
                "Avast Antivirus",
                r#""C:\Program Files\Avast Software\Avast\AvastSvc.exe""#,
                auto,
                ServiceState::Running,
            )
            .with_service_info(
                "Spooler",
                "Print Spooler",
                r"C:\Windows\System32\spoolsv.exe",
                auto,
                ServiceState::Running,
            )
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("opticore-autostart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lists_third_party_only_and_protects_security() {
        let m = machine();
        let sys = System::mock(&m);
        let items = scan(&sys, &HashSet::new());
        let names: Vec<_> = items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"Adobe Acrobat Update Task"));
        assert!(names.contains(&"Some Vendor Helper Service"));
        assert!(
            !names.iter().any(|n| n.contains("Defrag")),
            "Windows task listed"
        );
        assert!(!names.contains(&"Print Spooler"), "Windows service listed");
        let edge = items
            .iter()
            .find(|i| i.name.contains("EdgeUpdate"))
            .unwrap();
        assert_eq!(edge.protected, Some(Protection::BrowserUpdate));
        let avast = items.iter().find(|i| i.key == "AvastSvc").unwrap();
        assert_eq!(avast.protected, Some(Protection::Security));
        let adobe = items.iter().find(|i| i.name.starts_with("Adobe")).unwrap();
        assert!(adobe.updater);
    }

    #[test]
    fn task_and_service_round_trip() {
        let m = machine();
        let sys = System::mock(&m);
        let mut j = Journal::open(temp_dir("rt"), sys.clone()).unwrap();
        let items = scan(&sys, &HashSet::new());
        let task = items
            .iter()
            .find(|i| i.kind == Kind::Task && i.protected.is_none())
            .unwrap();
        let svc = items.iter().find(|i| i.key == "SomeVendorHelper").unwrap();

        set_enabled(&mut j, task, false).unwrap();
        set_enabled(&mut j, svc, false).unwrap();
        assert_eq!(m.is_enabled(&task.key).unwrap(), Some(false));
        assert_eq!(
            m.config("SomeVendorHelper").unwrap().unwrap().start_type,
            StartType::Manual
        );

        // Still listed (journaled) and shown as off.
        let journaled: HashSet<String> = j
            .applied_entries()
            .iter()
            .map(|e| e.tweak_id.clone())
            .collect();
        let again = scan(&sys, &journaled);
        let svc2 = again.iter().find(|i| i.key == "SomeVendorHelper").unwrap();
        assert!(!svc2.enabled);

        // Turning back on undoes our entries.
        set_enabled(&mut j, svc2, true).unwrap();
        assert_eq!(
            m.config("SomeVendorHelper").unwrap().unwrap().start_type,
            StartType::Automatic
        );
        j.revert_all();
        assert_eq!(m.is_enabled(&task.key).unwrap(), Some(true));
    }

    #[test]
    fn protected_items_are_refused() {
        let m = machine();
        let sys = System::mock(&m);
        let mut j = Journal::open(temp_dir("prot"), sys.clone()).unwrap();
        let items = scan(&sys, &HashSet::new());
        let avast = items.iter().find(|i| i.key == "AvastSvc").unwrap();
        assert!(set_enabled(&mut j, avast, false).is_err());
        assert_eq!(
            m.config("AvastSvc").unwrap().unwrap().start_type,
            StartType::Automatic
        );
    }
}
