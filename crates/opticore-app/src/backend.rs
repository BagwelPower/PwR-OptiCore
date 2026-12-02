//! Wiring between the UI and the core: which system the tweaks act on and
//! what happens at start-up.

use opticore_core::journal::Journal;
use opticore_core::os::OsInfo;
use opticore_core::paths::AppPaths;
use opticore_core::sys::System;
use opticore_core::sys::session::OtherUser;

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
pub fn startup(paths: &AppPaths) -> opticore_core::Result<Startup> {
    // Before anything resolves per-user registry keys or folders.
    let other_user = opticore_core::sys::session::detect_other_user();
    if let Some(u) = &other_user {
        tracing::warn!(
            ?u,
            "elevated as a different user; per-user changes go to the signed-in user"
        );
    }
    let system = system(other_user.as_ref());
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
fn demo_machine() -> opticore_core::sys::mock::MockSystem {
    use opticore_core::sys::registry::{RegKey, RegValue};
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let cv = RegKey::hklm(opticore_core::os::CURRENT_VERSION_KEY);
    opticore_core::sys::mock::MockSystem::new()
        .with_value(&cv, "CurrentBuildNumber", RegValue::String("22631".into()))
        .with_value(&cv, "UBR", RegValue::Dword(4460))
        .with_value(&cv, "EditionID", RegValue::String("Professional".into()))
        .with_value(&cv, "DisplayVersion", RegValue::String("23H2".into()))
        .with_value(
            &cv,
            "ProductName",
            RegValue::String("Windows 10 Pro (demo)".into()),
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
            opticore_core::sys::services::ServiceConfig {
                start_type: opticore_core::sys::services::StartType::Automatic,
                delayed_auto_start: false,
            },
            opticore_core::sys::services::ServiceState::Running,
        )
        .with_task(opticore_core::tweaks::privacy::TELEMETRY_TASKS[0], true)
        .with_task(opticore_core::tweaks::privacy::TELEMETRY_TASKS[2], true)
        .with_value(
            &RegKey::hklm(run),
            "SecurityHealth",
            RegValue::ExpandString(r"%windir%\system32\SecurityHealthSystray.exe".into()),
        )
}
