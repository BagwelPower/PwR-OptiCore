//! Diagnostic report: one text file to attach to a bug report. It is only
//! written to a file the user picks; the application never sends it
//! anywhere.

use std::fmt::Write as _;
use std::path::Path;

use crate::journal::Journal;
use crate::metrics::SystemReport;

/// Last lines of the log included in the report.
const LOG_LINES: usize = 300;

pub fn build(
    report: Option<&SystemReport>,
    journal: Option<&Journal>,
    log_file: &Path,
    extra: &[(&str, String)],
) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{} {} — diagnostic report",
        crate::APP_NAME,
        crate::APP_VERSION
    );
    let _ = writeln!(s, "language: {:?}", crate::i18n::language());
    for (k, v) in extra {
        let _ = writeln!(s, "{k}: {v}");
    }
    let _ = writeln!(s);

    if let Some(r) = report {
        let _ = writeln!(s, "== System ==");
        if let Some(os) = &r.os {
            let _ = writeln!(
                s,
                "windows: {} (edition {:?}, id {})",
                os.display_name(),
                os.edition,
                os.edition_id
            );
        }
        let hw = &r.hardware;
        let _ = writeln!(
            s,
            "cpu: {} ({:?} cores / {} threads)",
            hw.cpu_name, hw.physical_cores, hw.logical_cores
        );
        let _ = writeln!(s, "ram: {} bytes", hw.ram_total);
        let _ = writeln!(s, "system disk: {:?}", hw.system_disk);
        for g in &hw.gpus {
            let _ = writeln!(s, "gpu: {} ({:?} bytes)", g.name, g.memory);
        }
        let _ = writeln!(s, "power: {:?}", hw.power);
        let _ = writeln!(s, "snapshot: {:?}", r.snapshot);
        let _ = writeln!(s, "recommendation: {:?}", r.recommendation);
        let _ = writeln!(s);
    }

    if let Some(j) = journal {
        let _ = writeln!(
            s,
            "== Journal ({} entries, {} unreadable) ==",
            j.entries().len(),
            j.unreadable_files().len()
        );
        for e in j.entries() {
            let _ = writeln!(
                s,
                "{} {:?} created {} updated {}{}",
                e.tweak_id,
                e.state,
                e.created_at,
                e.updated_at,
                e.error
                    .as_ref()
                    .map(|x| format!(" error: {x}"))
                    .unwrap_or_default()
            );
            for c in &e.changes {
                let _ = writeln!(s, "    {}", c.describe());
            }
        }
        let _ = writeln!(s);
    }

    let _ = writeln!(s, "== Log (last {LOG_LINES} lines) ==");
    match std::fs::read_to_string(log_file) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().collect();
            for l in &lines[lines.len().saturating_sub(LOG_LINES)..] {
                let _ = writeln!(s, "{l}");
            }
        }
        Err(e) => {
            let _ = writeln!(s, "(log not readable: {e})");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_sections_and_log_tail() {
        let log = std::env::temp_dir().join(format!("opticore-diag-{}.log", std::process::id()));
        let content: String = (0..400).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&log, content).unwrap();
        let r = build(None, None, &log, &[("renderer", "software".into())]);
        assert!(r.contains("diagnostic report"));
        assert!(r.contains("renderer: software"));
        assert!(r.contains("line 399"));
        assert!(!r.contains("line 50\n"), "only the tail is included");
        let _ = std::fs::remove_file(&log);
    }
}
