//! File logging with `tracing`.
//!
//! Logs go to `%ProgramData%\PwR-OptiCore\logs\opticore.log`. When the file
//! grows past [`MAX_LOG_BYTES`] it is rotated to `opticore.1.log` at start-up,
//! so at most two files are kept. The level defaults to `info` and can be
//! changed with the `OPTICORE_LOG` environment variable (`debug`, `trace`...).

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const LOG_FILE: &str = "opticore.log";
const OLD_LOG_FILE: &str = "opticore.1.log";

/// Initialises the global subscriber. Returns the log file path, or `None`
/// if logging falls back to stderr only (directory not writable).
pub fn init(logs_dir: Option<&Path>) -> Option<PathBuf> {
    let level = std::env::var("OPTICORE_LOG")
        .ok()
        .and_then(|v| v.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::INFO);

    let file = logs_dir.and_then(|dir| open_log_file(dir).map(|f| (f, dir.join(LOG_FILE))));
    let (writer, path) = match file {
        Some((f, path)) if cfg!(debug_assertions) => (
            BoxMakeWriter::new(Mutex::new(f).and(std::io::stderr)),
            Some(path),
        ),
        Some((f, path)) => (BoxMakeWriter::new(Mutex::new(f)), Some(path)),
        None => (BoxMakeWriter::new(std::io::stderr), None),
    };

    let installed = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_target(true)
        .with_thread_names(true)
        .with_writer(writer)
        .try_init()
        .is_ok();

    if installed {
        install_panic_hook(path.clone());
    }
    path
}

fn open_log_file(dir: &Path) -> Option<File> {
    let path = dir.join(LOG_FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        // Best effort: if rotation fails we keep appending to the big file.
        let _ = std::fs::rename(&path, dir.join(OLD_LOG_FILE));
    }
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(f) => Some(f),
        Err(e) => {
            eprintln!("cannot open log file {}: {e}", path.display());
            None
        }
    }
}

/// Makes panics visible: written to the log and shown once in a message box
/// (release builds have no console, so a crash would otherwise be silent).
fn install_panic_hook(log: Option<PathBuf>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SHOWN: AtomicBool = AtomicBool::new(false);
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        tracing::error!(%location, %payload, "panic");
        default_hook(info);
        if !SHOWN.swap(true, Ordering::SeqCst) {
            let log = log
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "-".into());
            opticore_core::sys::dialog::show_error(
                &format!(
                    "{} — {}",
                    opticore_core::APP_NAME,
                    opticore_core::i18n::tr("crash.title")
                ),
                &opticore_core::i18n::tr_fmt(
                    "crash.body",
                    &[
                        ("app", opticore_core::APP_NAME),
                        ("error", &payload),
                        ("log", &log),
                    ],
                ),
            );
        }
    }));
}
