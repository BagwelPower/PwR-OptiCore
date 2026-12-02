//! Before/after report.
//!
//! A baseline [`Snapshot`] is saved before changes are applied. After the
//! user restarts Windows, a new snapshot is compared with it: boot time,
//! memory in use, startup items and running services.
//!
//! Boot time is only compared once Windows has logged a boot event that is
//! newer than the one in the baseline (event 100 is written a few minutes
//! after start-up).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::metrics::Snapshot;
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    pub snapshot: Snapshot,
    /// Tweak ids applied right after the baseline was taken (informative).
    #[serde(default)]
    pub applied: Vec<String>,
}

pub fn baseline_file(data_root: &Path) -> PathBuf {
    data_root.join("baseline.json")
}

impl Baseline {
    pub fn load(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text)
            .map_err(|e| tracing::warn!(path = %path.display(), error = %e, "unreadable baseline"))
            .ok()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(|source| CoreError::Json {
            path: path.to_owned(),
            source,
        })?;
        std::fs::write(path, json).map_err(|e| CoreError::io(path, e))?;
        tracing::info!(path = %path.display(), "baseline saved");
        Ok(())
    }

    pub fn delete(path: &Path) {
        if let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error = %e, "cannot delete baseline");
        }
    }
}

/// One compared figure. Lower is better for all of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delta {
    pub before: f64,
    pub after: f64,
}

impl Delta {
    pub fn new(before: f64, after: f64) -> Self {
        Self { before, after }
    }
    pub fn change(&self) -> f64 {
        self.after - self.before
    }
    /// Relative change in percent (negative = improvement).
    pub fn percent(&self) -> Option<f64> {
        (self.before > 0.0).then(|| (self.after - self.before) * 100.0 / self.before)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ReportState {
    /// Windows has not been restarted since the baseline.
    NeedsRestart,
    /// Restarted, but the boot event of the new start-up is not logged yet.
    WaitingForBootEvent,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub state: ReportState,
    pub boot_ms: Option<Delta>,
    pub ram_used: Delta,
    pub startup_items: Option<Delta>,
    pub running_services: Option<Delta>,
    pub baseline_taken_at: u64,
}

/// Did Windows start after `baseline` was taken?
pub fn restarted_since(baseline: &Snapshot, now: &Snapshot) -> bool {
    let boot_time_now = now.taken_at.saturating_sub(now.uptime_secs);
    boot_time_now > baseline.taken_at
}

pub fn compare(baseline: &Baseline, now: &Snapshot) -> Comparison {
    let b = &baseline.snapshot;
    let restarted = restarted_since(b, now);
    let opt = |x: Option<usize>, y: Option<usize>| match (x, y) {
        (Some(x), Some(y)) => Some(Delta::new(x as f64, y as f64)),
        _ => None,
    };
    let boot_ms = match (&b.boot, &now.boot) {
        (Ok(old), Ok(new)) if new.logged_at.is_some() && new.logged_at != old.logged_at => {
            Some(Delta::new(old.total_ms as f64, new.total_ms as f64))
        }
        _ => None,
    };
    let state = if !restarted {
        ReportState::NeedsRestart
    } else if boot_ms.is_none() && b.boot.is_ok() {
        ReportState::WaitingForBootEvent
    } else {
        ReportState::Ready
    };
    Comparison {
        state,
        boot_ms,
        ram_used: Delta::new(b.ram_used as f64, now.ram_used as f64),
        startup_items: opt(b.startup_items, now.startup_items),
        running_services: opt(b.running_services, now.running_services),
        baseline_taken_at: b.taken_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{BootTime, BootTimeUnavailable};

    fn snap(taken_at: u64, uptime: u64, ram: u64, boot: Option<(u64, &str)>) -> Snapshot {
        Snapshot {
            taken_at,
            uptime_secs: uptime,
            ram_used: ram,
            self_memory: 0,
            ram_total: 16,
            cpu_percent: 1.0,
            process_count: 100,
            running_services: Some(100),
            startup_items: Some(10),
            boot: boot.map_or(Err(BootTimeUnavailable::NoEvent), |(ms, at)| {
                Ok(BootTime {
                    total_ms: ms,
                    main_path_ms: None,
                    post_boot_ms: None,
                    logged_at: Some(at.into()),
                })
            }),
        }
    }

    #[test]
    fn states() {
        let base = Baseline {
            snapshot: snap(10_000, 5_000, 4000, Some((60_000, "2026-01-01T00:00:00Z"))),
            applied: vec![],
        };
        // Same boot: no restart.
        let c = compare(
            &base,
            &snap(11_000, 6_000, 3000, Some((60_000, "2026-01-01T00:00:00Z"))),
        );
        assert_eq!(c.state, ReportState::NeedsRestart);
        // Restarted, but no new boot event yet.
        let c = compare(
            &base,
            &snap(20_000, 100, 3000, Some((60_000, "2026-01-01T00:00:00Z"))),
        );
        assert_eq!(c.state, ReportState::WaitingForBootEvent);
        // Restarted with a new event.
        let c = compare(
            &base,
            &snap(20_000, 600, 3000, Some((45_000, "2026-01-02T00:00:00Z"))),
        );
        assert_eq!(c.state, ReportState::Ready);
        let boot = c.boot_ms.unwrap();
        assert_eq!(boot.change(), -15_000.0);
        assert_eq!(boot.percent(), Some(-25.0));
        assert_eq!(c.ram_used.change(), -1000.0);
    }

    #[test]
    fn no_boot_data_at_all_is_still_ready_after_restart() {
        let base = Baseline {
            snapshot: snap(10_000, 5_000, 4000, None),
            applied: vec![],
        };
        let c = compare(&base, &snap(20_000, 100, 3000, None));
        assert_eq!(c.state, ReportState::Ready);
        assert!(c.boot_ms.is_none());
    }

    #[test]
    fn save_and_load() {
        let p = std::env::temp_dir().join(format!("opticore-baseline-{}.json", std::process::id()));
        let b = Baseline {
            snapshot: snap(1, 1, 1, Some((1, "x"))),
            applied: vec!["a".into()],
        };
        b.save(&p).unwrap();
        assert_eq!(Baseline::load(&p), Some(b));
        Baseline::delete(&p);
        assert!(Baseline::load(&p).is_none());
    }
}
