//! System restore point around a batch of changes.
//!
//! The journal is the real safety net; a restore point is an extra layer.
//! Two situations are reported to the user instead of hidden:
//!
//! * **System Protection is off** — `SRSetRestorePointW` fails with
//!   `ERROR_SERVICE_DISABLED`.
//! * **Frequency limit** — since Windows 8, Windows silently skips creating a
//!   point if one was created in the last 24 hours (configurable with
//!   `SystemRestorePointCreationFrequency` under
//!   `HKLM\Software\Microsoft\Windows NT\CurrentVersion\SystemRestore`). The
//!   call still succeeds and returns the sequence number of the earlier
//!   point. The API has no explicit "skipped" signal, so we remember the last
//!   sequence number we received and treat a non-increasing number as
//!   "probably skipped". This heuristic must be verified on a real machine.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sys::System;
use crate::sys::registry::RegKey;
pub use crate::sys::restore::RestoreFailure;

pub const SYSTEM_RESTORE_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
/// Default frequency limit (minutes) when the registry value is absent.
pub const DEFAULT_FREQUENCY_MINUTES: u32 = 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestorePointStatus {
    Created {
        sequence: i64,
    },
    /// Windows most likely reused a recent point instead of creating one.
    ProbablySkipped {
        sequence: i64,
        frequency_minutes: u32,
    },
    Failed(RestoreFailure),
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    last_sequence: Option<i64>,
}

/// An open restore point; call [`finish`](Self::finish) after the batch.
#[derive(Debug)]
pub struct RestorePoint {
    sys: System,
    sequence: Option<i64>,
    pub status: RestorePointStatus,
}

impl RestorePoint {
    /// Starts a restore point. Never fails: problems are in `status`.
    pub fn begin(sys: &System, state_file: &Path, description: &str) -> Self {
        let frequency_minutes = sys
            .registry
            .get_value(
                &RegKey::hklm(SYSTEM_RESTORE_KEY),
                "SystemRestorePointCreationFrequency",
            )
            .ok()
            .flatten()
            .and_then(|v| v.as_dword())
            .unwrap_or(DEFAULT_FREQUENCY_MINUTES);

        let previous = load_state(state_file).last_sequence;
        let (status, sequence) = match sys.restore.begin(description) {
            Ok(seq) => {
                save_state(state_file, seq);
                if previous.is_some_and(|p| seq <= p) {
                    (
                        RestorePointStatus::ProbablySkipped {
                            sequence: seq,
                            frequency_minutes,
                        },
                        // Do not "end" a point that is not ours.
                        None,
                    )
                } else {
                    (RestorePointStatus::Created { sequence: seq }, Some(seq))
                }
            }
            Err(f) => (RestorePointStatus::Failed(f), None),
        };
        tracing::info!(?status, "restore point");
        Self {
            sys: sys.clone(),
            sequence,
            status,
        }
    }

    /// Completes the restore point, or cancels it (removing it) if nothing
    /// was changed.
    pub fn finish(self, anything_changed: bool) {
        let Some(seq) = self.sequence else { return };
        let result = if anything_changed {
            self.sys.restore.end(seq)
        } else {
            self.sys.restore.cancel(seq)
        };
        if let Err(e) = result {
            tracing::warn!(error = %e, sequence = seq, "could not finish restore point");
        }
    }
}

fn load_state(path: &Path) -> State {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_state(path: &Path, seq: i64) {
    let state = State {
        last_sequence: Some(seq),
    };
    let result = serde_json::to_string(&state)
        .map_err(|e| e.to_string())
        .and_then(|j| std::fs::write(path, j).map_err(|e| e.to_string()));
    if let Err(e) = result {
        tracing::warn!(path = %path.display(), error = %e, "cannot save restore point state");
    }
}

/// Default location of the restore point state file.
pub fn state_file(data_root: &Path) -> PathBuf {
    data_root.join("restore.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::mock::MockSystem;
    use crate::sys::registry::RegValue;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "opticore-restore-{name}-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn created_then_finished() {
        let m = MockSystem::new().with_restore_result(Ok(10));
        let f = tmp("created");
        let rp = RestorePoint::begin(&System::mock(&m), &f, "PwR OptiCore");
        assert_eq!(rp.status, RestorePointStatus::Created { sequence: 10 });
        rp.finish(true);
        assert_eq!(m.restore_log(), vec!["begin PwR OptiCore", "end 10"]);
    }

    #[test]
    fn cancelled_when_nothing_changed() {
        let m = MockSystem::new().with_restore_result(Ok(3));
        let f = tmp("cancel");
        RestorePoint::begin(&System::mock(&m), &f, "x").finish(false);
        assert_eq!(m.restore_log(), vec!["begin x", "cancel 3"]);
    }

    #[test]
    fn same_sequence_twice_is_probably_skipped() {
        let f = tmp("skip");
        let m = MockSystem::new().with_restore_result(Ok(7));
        RestorePoint::begin(&System::mock(&m), &f, "a").finish(true);
        let m2 = MockSystem::new().with_restore_result(Ok(7)).with_value(
            &RegKey::hklm(SYSTEM_RESTORE_KEY),
            "SystemRestorePointCreationFrequency",
            RegValue::Dword(60),
        );
        let rp = RestorePoint::begin(&System::mock(&m2), &f, "b");
        assert_eq!(
            rp.status,
            RestorePointStatus::ProbablySkipped {
                sequence: 7,
                frequency_minutes: 60
            }
        );
        rp.finish(true);
        // Not ended: it is not our point.
        assert_eq!(m2.restore_log(), vec!["begin b"]);
    }

    #[test]
    fn disabled_is_reported() {
        let m = MockSystem::new().with_restore_result(Err(RestoreFailure::Disabled));
        let rp = RestorePoint::begin(&System::mock(&m), &tmp("disabled"), "x");
        assert_eq!(
            rp.status,
            RestorePointStatus::Failed(RestoreFailure::Disabled)
        );
    }
}
