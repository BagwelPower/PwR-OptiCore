//! Applying several tweaks at once, with a restore point first.
//!
//! Each tweak is its own transaction: one failing tweak is rolled back and
//! the others still go through. The caller gets an event per step, so a UI
//! running this on a worker thread can show progress.

use std::path::PathBuf;

use crate::journal::{Entry, Journal};
use crate::os::OsInfo;
use crate::restore::{RestorePoint, RestorePointStatus};
use crate::tweak::Tweak;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    Unsupported,
    AlreadyApplied,
}

#[derive(Debug, Clone)]
pub enum BatchEvent {
    RestorePoint(RestorePointStatus),
    Started {
        tweak_id: String,
        index: usize,
        total: usize,
    },
    Skipped {
        tweak_id: String,
        reason: SkipReason,
    },
    Applied {
        tweak_id: String,
        changes: usize,
    },
    Failed {
        tweak_id: String,
        error: String,
    },
}

#[derive(Debug, Clone)]
pub struct BatchOptions {
    /// Create a restore point first (state file for the skip heuristic).
    pub restore_point: Option<PathBuf>,
    pub description: String,
}

#[derive(Debug, Default)]
pub struct BatchReport {
    pub restore_point: Option<RestorePointStatus>,
    pub applied: Vec<Entry>,
    pub skipped: Vec<(String, SkipReason)>,
    pub failed: Vec<(String, String)>,
}

/// Applies one tweak. Tweaks in the same exclusive group (e.g. power plans)
/// that are applied are undone first, so their "previous value" stays the
/// user's original setting.
pub fn apply_one(journal: &mut Journal, tweak: &dyn Tweak) -> crate::Result<Entry> {
    if let Some(group) = tweak.exclusive_group() {
        let others: Vec<String> = crate::tweaks::all()
            .iter()
            .filter(|t| t.id() != tweak.id() && t.exclusive_group() == Some(group))
            .filter(|t| journal.applied_entry(t.id()).is_some())
            .map(|t| t.id().to_owned())
            .collect();
        for id in others {
            let report = journal.revert_tweak(&id)?;
            if !report.is_complete() {
                return Err(crate::journal::JournalError::IncompleteRevert(id).into());
            }
        }
    }
    journal.apply(tweak.id(), |tx| tweak.apply(tx))
}

pub fn apply_batch(
    journal: &mut Journal,
    os: &OsInfo,
    tweaks: &[&dyn Tweak],
    options: &BatchOptions,
    mut on_event: impl FnMut(&BatchEvent),
) -> BatchReport {
    let mut report = BatchReport::default();
    let mut emit = |e: BatchEvent, report: &mut BatchReport| {
        on_event(&e);
        match e {
            BatchEvent::RestorePoint(s) => report.restore_point = Some(s),
            BatchEvent::Skipped { tweak_id, reason } => report.skipped.push((tweak_id, reason)),
            BatchEvent::Failed { tweak_id, error } => report.failed.push((tweak_id, error)),
            BatchEvent::Started { .. } | BatchEvent::Applied { .. } => {}
        }
    };

    let todo: Vec<&dyn Tweak> = tweaks
        .iter()
        .copied()
        .filter(|t| {
            let reason = if !t.support(os).is_supported() {
                Some(SkipReason::Unsupported)
            } else if journal.applied_entry(t.id()).is_some() {
                Some(SkipReason::AlreadyApplied)
            } else {
                None
            };
            match reason {
                Some(r) => {
                    emit(
                        BatchEvent::Skipped {
                            tweak_id: t.id().into(),
                            reason: r,
                        },
                        &mut report,
                    );
                    false
                }
                None => true,
            }
        })
        .collect();

    if todo.is_empty() {
        return report;
    }

    let restore = options.restore_point.as_ref().map(|state| {
        let rp = RestorePoint::begin(journal.system(), state, &options.description);
        emit(BatchEvent::RestorePoint(rp.status.clone()), &mut report);
        rp
    });

    let total = todo.len();
    for (index, tweak) in todo.into_iter().enumerate() {
        let id = tweak.id().to_owned();
        emit(
            BatchEvent::Started {
                tweak_id: id.clone(),
                index,
                total,
            },
            &mut report,
        );
        match apply_one(journal, tweak) {
            Ok(entry) => {
                emit(
                    BatchEvent::Applied {
                        tweak_id: id,
                        changes: entry.changes.len(),
                    },
                    &mut report,
                );
                report.applied.push(entry);
            }
            Err(e) => emit(
                BatchEvent::Failed {
                    tweak_id: id,
                    error: e.to_string(),
                },
                &mut report,
            ),
        }
    }

    let changed = report.applied.iter().any(|e| !e.changes.is_empty());
    if let Some(rp) = restore {
        rp.finish(changed);
    }
    report
}
