//! Scheduled automatic maintenance: a weekly Task Scheduler task that runs
//! `pwr-opticore-cli maintenance` (temp folders and error reports only — the
//! same rules as the Cleanup page, never the Recycle Bin, never tweaks).
//!
//! The task runs elevated ("highest privileges") as the signed-in
//! administrator while they are signed in, not on battery. Because an
//! elevated task starts that executable without a UAC prompt, the CLI must
//! live in a folder standard users cannot write to: it is only offered when
//! the CLI is installed under Program Files.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

/// Task name in the root folder of Task Scheduler.
pub const TASK_NAME: &str = "PwR-OptiCore weekly maintenance";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// Full path of `pwr-opticore-cli.exe`, if it is next to the app.
    pub cli: Option<PathBuf>,
    /// `C:\Program Files`.
    pub program_files: Option<PathBuf>,
    /// SID of the user the task runs as.
    pub user_sid: Option<String>,
}

static SETUP: OnceLock<Setup> = OnceLock::new();

/// Called once at start-up by the front end.
pub fn configure(setup: Setup) {
    let _ = SETUP.set(setup);
}

/// Why the task cannot be offered, if it cannot.
pub fn unavailable_reason(setup: Option<&Setup>) -> Option<&'static str> {
    let Some(s) = setup else {
        return Some("support.cli_missing");
    };
    let Some(cli) = &s.cli else {
        return Some("support.cli_missing");
    };
    let in_program_files = s
        .program_files
        .as_ref()
        .is_some_and(|pf| is_within(cli, pf));
    if !in_program_files {
        return Some("support.install_program_files");
    }
    if s.user_sid.is_none() {
        return Some("support.cli_missing");
    }
    None
}

fn is_within(path: &Path, dir: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    let (p, d) = (norm(path), norm(dir));
    p.starts_with(&format!("{d}\\"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Task Scheduler 1.2 XML (Windows 7+ schema): weekly on Sunday 12:00, run
/// as soon as possible if missed, not on battery, one hour limit.
pub fn task_xml(cli: &Path, user_sid: &str, description: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>{author}</Author>
    <Description>{description}</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>2026-01-04T12:00:00</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByWeek>
        <DaysOfWeek><Sunday /></DaysOfWeek>
        <WeeksInterval>1</WeeksInterval>
      </ScheduleByWeek>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowHardTerminate>true</AllowHardTerminate>
    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{cli}"</Command>
      <Arguments>maintenance</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        author = xml_escape(crate::APP_NAME),
        description = xml_escape(description),
        sid = xml_escape(user_sid),
        cli = xml_escape(&cli.display().to_string()),
    )
}

pub struct ScheduledMaintenance;

impl Tweak for ScheduledMaintenance {
    fn id(&self) -> &'static str {
        "maintenance.weekly_cleanup"
    }
    fn name(&self) -> String {
        tr("tweak.maintenance.name")
    }
    fn description(&self) -> String {
        tr("tweak.maintenance.desc")
    }
    fn category(&self) -> Category {
        Category::Cleanup
    }
    fn risk(&self) -> Risk {
        // Deletes files on its own, without asking each time.
        Risk::Medium
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[]
    }
    fn support(&self, _os: &OsInfo) -> Support {
        match unavailable_reason(SETUP.get()) {
            None => Support::Supported,
            Some(reason_key) => Support::Unsupported { reason_key },
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(match sys.tasks.is_enabled(TASK_NAME)? {
            Some(true) => TweakStatus::Applied,
            Some(false) => TweakStatus::Partial,
            None => TweakStatus::NotApplied,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        let setup = SETUP.get();
        if let Some(reason) = unavailable_reason(setup) {
            return Err(crate::sys::SysError::Unsupported(tr(reason)).into());
        }
        let (Some(cli), Some(sid)) = (
            setup.and_then(|s| s.cli.as_ref()),
            setup.and_then(|s| s.user_sid.as_ref()),
        ) else {
            return Err(crate::sys::SysError::Unsupported(tr("support.cli_missing")).into());
        };
        tx.register_task(
            TASK_NAME,
            &task_xml(cli, sid, &tr("tweak.maintenance.task_desc")),
        )
    }
    fn applies_to_process_user(&self) -> bool {
        // The task runs as the process user; with another administrator
        // elevated it would clean that administrator's folders.
        true
    }
    fn technical_details(&self) -> Vec<String> {
        vec![
            format!("Task Scheduler: \\{TASK_NAME} (weekly, Sunday 12:00, highest privileges, not on battery)"),
            "Action: pwr-opticore-cli.exe maintenance (user Temp, Windows Temp, error reports; files unchanged for 24 h)".into(),
        ]
    }
}

/// For tests: configure with explicit values on a fresh process.
pub fn setup_for_tests() {
    configure(Setup {
        cli: Some(PathBuf::from(
            r"C:\Program Files\PwR OptiCore\pwr-opticore-cli.exe",
        )),
        program_files: Some(PathBuf::from(r"C:\Program Files")),
        user_sid: Some("S-1-5-21-1-2-3-1001".into()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_rules() {
        let pf = Some(PathBuf::from(r"C:\Program Files"));
        let sid = Some("S-1".to_owned());
        let mk = |cli: Option<&str>| Setup {
            cli: cli.map(PathBuf::from),
            program_files: pf.clone(),
            user_sid: sid.clone(),
        };
        assert_eq!(unavailable_reason(None), Some("support.cli_missing"));
        assert_eq!(
            unavailable_reason(Some(&mk(None))),
            Some("support.cli_missing")
        );
        assert_eq!(
            unavailable_reason(Some(&mk(Some(
                r"C:\Users\me\Downloads\pwr-opticore-cli.exe"
            )))),
            Some("support.install_program_files")
        );
        // "C:\Program Files Evil" must not count as inside "C:\Program Files".
        assert_eq!(
            unavailable_reason(Some(&mk(Some(r"C:\Program Files Evil\x.exe")))),
            Some("support.install_program_files")
        );
        assert_eq!(
            unavailable_reason(Some(&mk(Some(
                r"C:\Program Files\PwR OptiCore\pwr-opticore-cli.exe"
            )))),
            None
        );
    }

    #[test]
    fn xml_is_escaped_and_complete() {
        let x = task_xml(
            Path::new(r"C:\Program Files\A&B\cli.exe"),
            "S-1-5-21-1",
            "Weekly <cleanup>",
        );
        assert!(x.contains(r#"<Command>"C:\Program Files\A&amp;B\cli.exe"</Command>"#));
        assert!(x.contains("<Description>Weekly &lt;cleanup&gt;</Description>"));
        assert!(x.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(x.contains("<DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries>"));
        assert!(x.contains("<Arguments>maintenance</Arguments>"));
    }
}
