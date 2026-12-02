//! Start-up shared by the desktop app and the command-line tool: which
//! system the tweaks act on, the signed-in user, the Windows version, and
//! crash recovery of the journal.

use crate::journal::Journal;
use crate::os::OsInfo;
use crate::paths::AppPaths;
use crate::sys::System;
use crate::sys::session::OtherUser;

/// The machine the app works on. On Windows this is the real system; on
/// other platforms (development only) an in-memory mock, so the UI can be
/// run without touching anything.
pub fn system(other_user: Option<&OtherUser>) -> System {
    #[cfg(windows)]
    {
        System::native(other_user.map(|u| u.sid.clone()))
    }
    #[cfg(not(windows))]
    {
        let _ = other_user;
        System::mock(&demo_machine())
    }
}

pub struct Startup {
    pub system: System,
    /// Set when the app runs as another administrator than the signed-in user.
    pub other_user: Option<OtherUser>,
    pub os: Option<OsInfo>,
    /// Number of interrupted applies that were rolled back.
    pub recovered: usize,
}

/// Opens the journal and rolls back anything an earlier crash left half
/// applied. Runs before the window opens; it only touches entries that were
/// interrupted, which is normally none, so it is quick.
pub fn startup(paths: &AppPaths) -> crate::Result<Startup> {
    startup_with(paths, true)
}

/// Like [`startup`]; `recover = false` skips crash recovery (read-only use
/// without administrator rights).
pub fn startup_with(paths: &AppPaths, recover: bool) -> crate::Result<Startup> {
    // Before anything resolves per-user registry keys or folders.
    let other_user = crate::sys::session::detect_other_user();
    if let Some(u) = &other_user {
        tracing::warn!(
            ?u,
            "elevated as a different user; per-user changes go to the signed-in user"
        );
    }
    let system = system(other_user.as_ref());
    configure_maintenance();
    let os = match OsInfo::detect(system.registry.as_ref()) {
        Ok(os) if os.build == 0 => {
            tracing::warn!("Windows version not found in the registry");
            None
        }
        Ok(os) => {
            tracing::info!(os = %os.display_name(), edition = ?os.edition, "operating system");
            Some(os)
        }
        Err(e) => {
            tracing::warn!(error = %e, "cannot detect Windows version");
            None
        }
    };

    if !recover {
        return Ok(Startup {
            system,
            other_user,
            os,
            recovered: 0,
        });
    }
    let mut journal = Journal::open(paths.journal_dir(), system.clone())?;
    if !journal.unreadable_files().is_empty() {
        tracing::error!(files = ?journal.unreadable_files(), "some journal entries cannot be read");
    }
    let reports = journal.recover();
    for r in &reports {
        if r.is_complete() {
            tracing::warn!(tweak = %r.tweak_id, "interrupted change rolled back");
        } else {
            tracing::error!(tweak = %r.tweak_id, "interrupted change could only partly be rolled back");
        }
    }
    Ok(Startup {
        system,
        other_user,
        os,
        recovered: reports.len(),
    })
}

/// A few startup entries so the UI can be exercised off Windows.
#[cfg(not(windows))]
fn demo_machine() -> crate::sys::mock::MockSystem {
    use crate::sys::registry::{RegKey, RegValue};
    use crate::sys::tasks::TriggerKind;
    let auto = crate::sys::services::ServiceConfig {
        start_type: crate::sys::services::StartType::Automatic,
        delayed_auto_start: false,
    };
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let cv = RegKey::hklm(crate::os::CURRENT_VERSION_KEY);
    crate::sys::mock::MockSystem::new()
        .with_value(&cv, "CurrentBuildNumber", RegValue::String("22631".into()))
        .with_value(&cv, "UBR", RegValue::Dword(4460))
        .with_value(&cv, "EditionID", RegValue::String("Professional".into()))
        .with_value(&cv, "DisplayVersion", RegValue::String("23H2".into()))
        .with_value(
            &cv,
            "ProductName",
            RegValue::String(if std::env::var_os("OPTICORE_DEMO_HARDWARE").is_some() {
                "Windows 10 Pro".into()
            } else {
                "Windows 10 Pro (demo)".into()
            }),
        )
        .with_value(
            &RegKey::hkcu(run),
            "OneDrive",
            RegValue::String(
                r#""C:\Users\demo\AppData\Local\Microsoft\OneDrive\OneDrive.exe" /background"#
                    .into(),
            ),
        )
        .with_value(
            &RegKey::hkcu(run),
            "Spotify",
            RegValue::String(
                r#""C:\Users\demo\AppData\Roaming\Spotify\Spotify.exe" --autostart"#.into(),
            ),
        )
        .with_service(
            "DiagTrack",
            crate::sys::services::ServiceConfig {
                start_type: crate::sys::services::StartType::Automatic,
                delayed_auto_start: false,
            },
            crate::sys::services::ServiceState::Running,
        )
        .with_service(
            "MapsBroker",
            crate::sys::services::ServiceConfig {
                start_type: crate::sys::services::StartType::Automatic,
                delayed_auto_start: true,
            },
            crate::sys::services::ServiceState::Running,
        )
        .with_app("Microsoft.BingNews", "Microsoft News")
        .with_app(
            "Microsoft.MicrosoftSolitaireCollection",
            "Solitaire & Casual Games",
        )
        .with_app("Microsoft.WindowsCalculator", "Calculator")
        .with_app("king.com.CandyCrushSaga", "Candy Crush Saga")
        .with_task(crate::tweaks::privacy::TELEMETRY_TASKS[0], true)
        .with_task(crate::tweaks::privacy::TELEMETRY_TASKS[2], true)
        .with_value(
            &RegKey::hklm(run),
            "SecurityHealth",
            RegValue::ExpandString(r"%windir%\system32\SecurityHealthSystray.exe".into()),
        )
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
            &[TriggerKind::Logon, TriggerKind::Schedule],
        )
        .with_task_info(
            r"\Spotify\SpotifyWebHelperTask",
            true,
            Some(r"C:\Users\demo\AppData\Roaming\Spotify\SpotifyWebHelper.exe"),
            &[TriggerKind::Logon],
        )
        .with_service_info(
            "AdobeARMservice",
            "Adobe Acrobat Update Service",
            r#""C:\Program Files (x86)\Common Files\Adobe\ARM\1.0\armsvc.exe""#,
            auto,
            crate::sys::services::ServiceState::Running,
        )
        .with_service_info(
            "VendorTelemetrySvc",
            "Vendor Telemetry Service",
            r#""C:\Program Files\Vendor\Telemetry\telemetrysvc.exe" -service"#,
            auto,
            crate::sys::services::ServiceState::Running,
        )
}

/// Tells the scheduled-maintenance tweak where the command-line tool is.
fn configure_maintenance() {
    use crate::sys::known_folders::{KnownFolder, get};
    let cli = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(CLI_EXE)))
        .filter(|p| p.is_file());
    let setup = crate::tweaks::maintenance::Setup {
        cli,
        program_files: get(KnownFolder::ProgramFiles).ok(),
        user_sid: crate::sys::session::process_user_sid(),
    };
    tracing::info!(?setup, "maintenance setup");
    crate::tweaks::maintenance::configure(setup);
}

/// File name of the command-line tool, next to the app.
pub const CLI_EXE: &str = if cfg!(windows) {
    "pwr-opticore-cli.exe"
} else {
    "pwr-opticore-cli"
};
