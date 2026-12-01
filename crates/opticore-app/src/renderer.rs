//! Renderer selection with automatic fallback to the software renderer.
//!
//! Slint's winit backend only falls back to another renderer when the
//! renderer object cannot be *constructed*. A missing or broken OpenGL driver
//! usually fails later, when the window is shown, and a faulty driver may even
//! crash the process. We therefore add two layers on top:
//!
//! 1. **Error fallback:** if creating or showing the window fails with the
//!    GPU renderer, the app relaunches itself with `--software-renderer`.
//! 2. **Crash fallback:** before starting the GPU renderer a probe file is
//!    written; it is removed once the window has been on screen for a few
//!    seconds. If the probe still exists at the next start, the previous run
//!    died while starting the GPU renderer and the software renderer is used.
//!
//! In both cases `force_software_renderer` is saved in the settings and the UI
//! tells the user, who can switch it back in Settings.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Command-line flag used when relaunching after a GPU failure.
pub const SOFTWARE_FLAG: &str = "--software-renderer";
/// Marks a relaunch caused by a failure (the UI shows a notice).
pub const FALLBACK_FLAG: &str = "--renderer-fallback";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renderer {
    Gpu,
    Software,
}

impl Renderer {
    fn slint_name(self) -> &'static str {
        match self {
            Renderer::Gpu => "femtovg",
            Renderer::Software => "software",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub renderer: Renderer,
    /// The software renderer was chosen because the GPU renderer failed.
    pub fallback: bool,
}

/// Decides which renderer to use for this run.
pub fn choose(args: &[String], force_software: bool, probe: &Path) -> Choice {
    let from_flag = args.iter().any(|a| a == SOFTWARE_FLAG);
    let after_failure = args.iter().any(|a| a == FALLBACK_FLAG);
    let crashed_last_time = probe.exists();
    if crashed_last_time {
        tracing::warn!(probe = %probe.display(), "previous start with the GPU renderer did not complete");
        // Removed so a later explicit GPU attempt starts clean.
        let _ = std::fs::remove_file(probe);
    }

    if from_flag || force_software || crashed_last_time {
        Choice {
            renderer: Renderer::Software,
            fallback: after_failure || crashed_last_time,
        }
    } else {
        Choice {
            renderer: Renderer::Gpu,
            fallback: false,
        }
    }
}

/// Selects the Slint backend. Must run before any Slint component exists.
pub fn select_backend(renderer: Renderer) -> Result<(), slint::PlatformError> {
    // An explicit SLINT_BACKEND (debugging) takes precedence.
    if std::env::var_os("SLINT_BACKEND").is_some() {
        tracing::info!("SLINT_BACKEND is set, using Slint's own backend selection");
        return Ok(());
    }
    tracing::info!(renderer = renderer.slint_name(), "selecting Slint backend");
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(renderer.slint_name().into())
        .select()
}

/// Writes the crash probe before the GPU renderer is started.
pub fn arm_probe(probe: &Path) {
    if let Err(e) = std::fs::write(probe, b"gpu renderer starting") {
        tracing::warn!(probe = %probe.display(), error = %e, "cannot write renderer probe");
    }
}

/// Removes the crash probe once the GPU renderer has proven to work.
pub fn disarm_probe(probe: &Path) {
    match std::fs::remove_file(probe) {
        Ok(()) => tracing::debug!("renderer probe removed, GPU renderer is healthy"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(error = %e, "cannot remove renderer probe"),
    }
}

/// Starts a new instance of the app with the software renderer.
/// The process is already elevated, so the child inherits the token and no
/// second UAC prompt appears.
pub fn relaunch_with_software(args: &[String]) -> std::io::Result<()> {
    let exe: PathBuf = std::env::current_exe()?;
    let mut child_args: Vec<&str> = args
        .iter()
        .skip(1)
        .map(String::as_str)
        .filter(|a| *a != SOFTWARE_FLAG && *a != FALLBACK_FLAG)
        .collect();
    child_args.extend([SOFTWARE_FLAG, FALLBACK_FLAG]);
    tracing::warn!(exe = %exe.display(), ?child_args, "relaunching with the software renderer");
    Command::new(exe).args(child_args).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("opticore-probe-{name}-{}", std::process::id()))
    }

    fn args(extra: &[&str]) -> Vec<String> {
        std::iter::once("app")
            .chain(extra.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn gpu_by_default() {
        let c = choose(&args(&[]), false, &probe("none"));
        assert_eq!(c.renderer, Renderer::Gpu);
        assert!(!c.fallback);
    }

    #[test]
    fn user_setting_forces_software_without_notice() {
        let c = choose(&args(&[]), true, &probe("none2"));
        assert_eq!(c.renderer, Renderer::Software);
        assert!(!c.fallback);
    }

    #[test]
    fn relaunch_flags_mean_fallback() {
        let c = choose(
            &args(&[SOFTWARE_FLAG, FALLBACK_FLAG]),
            false,
            &probe("none3"),
        );
        assert_eq!(c.renderer, Renderer::Software);
        assert!(c.fallback);
    }

    #[test]
    fn leftover_probe_means_crash_fallback_and_is_cleared() {
        let p = probe("left");
        arm_probe(&p);
        let c = choose(&args(&[]), false, &p);
        assert_eq!(c.renderer, Renderer::Software);
        assert!(c.fallback);
        assert!(!p.exists());
    }
}
