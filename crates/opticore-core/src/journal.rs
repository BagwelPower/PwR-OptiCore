//! Change journal: every modification is recorded *before* it is made, so it
//! can always be undone.
//!
//! # Guarantees (PROJE.md §4)
//!
//! * **Write-ahead.** [`Transaction`] reads the current value, appends a
//!   [`Change`] holding the old and new state to the entry, writes the entry
//!   to disk (`fsync`), and only then touches the system. If the journal
//!   cannot be written, nothing is changed.
//! * **Atomic tweaks.** [`Journal::apply`] runs a tweak inside a
//!   transaction. If any step fails, the changes made so far are undone in
//!   reverse order and the entry is marked `RolledBack`.
//! * **Idempotent undo.** Undoing a change writes back the recorded old
//!   value. Doing that for a change that never happened (crash between the
//!   journal write and the system call) is harmless, so recovery can simply
//!   undo every recorded change.
//! * **Crash recovery.** An entry still `InProgress` at start-up belongs to
//!   an apply that was interrupted; [`Journal::recover`] rolls it back.
//!
//! One JSON file per entry lives in `%ProgramData%\PwR-OptiCore\journal\`,
//! a directory only Administrators/SYSTEM can write (see `sys::acl`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::sys::power::Guid;
use crate::sys::registry::{RegKey, RegValue};
use crate::sys::services::{ServiceConfig, ServiceState};
use crate::sys::spi::UiEffect;
use crate::sys::{SysError, System};
use crate::{CoreError, Result};

/// Current on-disk format. Bump when the structure changes incompatibly.
pub const FORMAT_VERSION: u32 = 1;

/// One recorded modification with everything needed to undo it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// `before`/`after` of `None` mean "value absent".
    RegistryValue {
        key: RegKey,
        name: String,
        /// Whether the key existed; if not, undo removes it again when empty.
        key_existed: bool,
        before: Option<RegValue>,
        after: Option<RegValue>,
    },
    ServiceConfig {
        service: String,
        before: ServiceConfig,
        after: ServiceConfig,
    },
    /// The service was stopped; undo starts it again if it was running.
    ServiceStopped {
        service: String,
        was_running: bool,
    },
    TaskEnabled {
        path: String,
        before: bool,
        after: bool,
    },
    PowerActiveScheme {
        before: Guid,
        after: Guid,
    },
    /// A scheduled task created by the app; undo deletes it.
    TaskRegistered {
        name: String,
    },
    /// A user interface effect set through SystemParametersInfo.
    UiEffect {
        effect: UiEffect,
        before: bool,
        after: bool,
    },
    /// A power scheme was created by duplicating `source`. `created` is
    /// filled in once the system returned the new GUID; undo deletes it.
    PowerSchemeDuplicated {
        source: Guid,
        created: Option<Guid>,
    },
}

impl Change {
    /// Short human-readable description (logs and the "Details" view).
    pub fn describe(&self) -> String {
        fn opt(v: &Option<RegValue>) -> String {
            v.as_ref()
                .map_or_else(|| "(absent)".into(), ToString::to_string)
        }
        match self {
            Change::RegistryValue {
                key,
                name,
                before,
                after,
                ..
            } => format!("{key}\\{name}: {} -> {}", opt(before), opt(after)),
            Change::ServiceConfig {
                service,
                before,
                after,
            } => format!(
                "service {service}: {:?}{} -> {:?}{}",
                before.start_type,
                if before.delayed_auto_start {
                    " (delayed)"
                } else {
                    ""
                },
                after.start_type,
                if after.delayed_auto_start {
                    " (delayed)"
                } else {
                    ""
                }
            ),
            Change::ServiceStopped {
                service,
                was_running,
            } => {
                format!("service {service}: stopped (was running: {was_running})")
            }
            Change::UiEffect {
                effect,
                before,
                after,
            } => {
                format!("UI effect {effect:?}: {before} -> {after}")
            }
            Change::TaskRegistered { name } => format!("scheduled task {name}: created"),
            Change::TaskEnabled {
                path,
                before,
                after,
            } => {
                format!("task {path}: enabled {before} -> {after}")
            }
            Change::PowerActiveScheme { before, after } => {
                format!("power scheme {before} -> {after}")
            }
            Change::PowerSchemeDuplicated { source, created } => match created {
                Some(g) => format!("power scheme {g} created from {source}"),
                None => format!("power scheme duplication from {source} (not completed)"),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    /// Being applied (or the app stopped while applying).
    InProgress,
    Applied,
    /// The apply failed and was undone automatically.
    RolledBack,
    /// Undone by the user.
    Reverted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub format: u32,
    pub id: String,
    pub tweak_id: String,
    /// Unix time (seconds).
    pub created_at: u64,
    pub updated_at: u64,
    pub state: EntryState,
    pub app_version: String,
    pub changes: Vec<Change>,
    /// Display name for entries that are not a catalogue tweak (for example
    /// the startup item's name). Not translated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Error that caused a rollback, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// How undoing one change went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoOutcome {
    Restored,
    /// Already had the original value; nothing written.
    AlreadyOriginal,
    /// Someone else changed it after we did; the original value was
    /// restored anyway and the user is told.
    RestoredAfterDrift {
        found: String,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoStep {
    pub change: Change,
    pub outcome: UndoOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevertReport {
    pub entry_id: String,
    pub tweak_id: String,
    pub steps: Vec<UndoStep>,
}

impl RevertReport {
    pub fn is_complete(&self) -> bool {
        self.steps
            .iter()
            .all(|s| !matches!(s.outcome, UndoOutcome::Failed(_)))
    }
    pub fn drifted(&self) -> impl Iterator<Item = &UndoStep> {
        self.steps
            .iter()
            .filter(|s| matches!(s.outcome, UndoOutcome::RestoredAfterDrift { .. }))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("{0} is already applied; undo it first")]
    AlreadyApplied(String),
    #[error("invalid tweak id {0:?}")]
    InvalidTweakId(String),
    #[error("no journal entry {0}")]
    UnknownEntry(String),
    #[error("journal entry {0} is not applied")]
    NotApplied(String),
    #[error("{0} is part of Windows security and is not changed by this application")]
    Protected(String),
    #[error("could not undo every change of {0}; see the log")]
    IncompleteRevert(String),
}

/// The journal: a directory of entries plus the system they apply to.
pub struct Journal {
    dir: PathBuf,
    sys: System,
    entries: Vec<Entry>,
    /// Files that could not be parsed (kept on disk, never deleted).
    unreadable: Vec<PathBuf>,
    counter: u32,
}

impl Journal {
    /// Opens (and creates) the journal directory and loads all entries.
    pub fn open(dir: impl Into<PathBuf>, sys: System) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::io(&dir, e))?;
        let mut entries = Vec::new();
        let mut unreadable = Vec::new();
        let read_dir = std::fs::read_dir(&dir).map_err(|e| CoreError::io(&dir, e))?;
        for item in read_dir {
            let path = item.map_err(|e| CoreError::io(&dir, e))?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            // Entries are only trusted if an elevated process wrote them.
            if !crate::sys::acl::owned_by_admins(&path) {
                tracing::error!(path = %path.display(), "journal entry not owned by administrators; ignored");
                unreadable.push(path);
                continue;
            }
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Entry>(&t).map_err(|e| e.to_string()));
            match parsed {
                Ok(entry) => entries.push(entry),
                Err(e) => {
                    tracing::error!(path = %path.display(), error = %e, "unreadable journal entry");
                    unreadable.push(path);
                }
            }
        }
        entries.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        tracing::info!(dir = %dir.display(), entries = entries.len(), "journal opened");
        Ok(Self {
            dir,
            sys,
            entries,
            unreadable,
            counter: 0,
        })
    }

    pub fn system(&self) -> &System {
        &self.sys
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// All entries, oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn unreadable_files(&self) -> &[PathBuf] {
        &self.unreadable
    }

    /// The applied entry of a tweak, if it is currently applied.
    pub fn applied_entry(&self, tweak_id: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.tweak_id == tweak_id && e.state == EntryState::Applied)
    }

    /// Entries that are applied, newest first (the order to undo them in).
    pub fn applied_entries(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .rev()
            .filter(|e| e.state == EntryState::Applied)
            .collect()
    }

    /// Runs `f` in a transaction for `tweak_id`. On error everything done so
    /// far is undone. Returns the committed entry (which may contain no
    /// changes if the system was already in the desired state).
    pub fn apply<F>(&mut self, tweak_id: &str, f: F) -> Result<Entry>
    where
        F: FnOnce(&mut Transaction<'_>) -> Result<()>,
    {
        self.apply_labeled(tweak_id, None, f)
    }

    /// Like [`apply`](Self::apply) with a display label stored in the entry.
    pub fn apply_labeled<F>(&mut self, tweak_id: &str, label: Option<String>, f: F) -> Result<Entry>
    where
        F: FnOnce(&mut Transaction<'_>) -> Result<()>,
    {
        if !crate::tweak::is_valid_id(tweak_id) {
            return Err(JournalError::InvalidTweakId(tweak_id.into()).into());
        }
        if self.applied_entry(tweak_id).is_some() {
            return Err(JournalError::AlreadyApplied(tweak_id.into()).into());
        }
        let now = unix_now();
        self.counter = self.counter.wrapping_add(1);
        let entry = Entry {
            format: FORMAT_VERSION,
            id: format!("{}-{:04}-{tweak_id}", unix_now_nanos(), self.counter),
            tweak_id: tweak_id.into(),
            created_at: now,
            updated_at: now,
            state: EntryState::InProgress,
            app_version: crate::APP_VERSION.into(),
            changes: Vec::new(),
            label,
            error: None,
        };
        // Write-ahead: the entry must exist on disk before any change.
        write_entry(&self.dir, &entry)?;
        tracing::info!(tweak = tweak_id, entry = %entry.id, "applying");

        let mut tx = Transaction {
            dir: &self.dir,
            sys: &self.sys,
            entry,
        };
        let result = f(&mut tx);
        let mut entry = tx.entry;

        match result {
            Ok(()) => {
                entry.state = EntryState::Applied;
                entry.updated_at = unix_now();
                if let Err(e) = write_entry(&self.dir, &entry) {
                    // The changes are on disk as InProgress; recovery will
                    // roll them back on next start. Undo now to be safe.
                    tracing::error!(error = %e, "cannot commit journal entry, rolling back");
                    let steps = undo_all(&self.sys, &entry);
                    let complete = steps
                        .iter()
                        .all(|s| !matches!(s.outcome, UndoOutcome::Failed(_)));
                    // In memory, mirror what is on disk: if everything was
                    // undone the entry is rolled back; otherwise it stays
                    // InProgress so start-up recovery retries the undo.
                    entry.state = if complete {
                        EntryState::RolledBack
                    } else {
                        EntryState::InProgress
                    };
                    entry.error = Some(e.to_string());
                    // Best effort: the disk may accept the smaller write.
                    let _ = write_entry(&self.dir, &entry);
                    self.entries.push(entry);
                    return Err(e);
                }
                tracing::info!(tweak = tweak_id, changes = entry.changes.len(), "applied");
                self.entries.push(entry.clone());
                Ok(entry)
            }
            Err(err) => {
                tracing::warn!(tweak = tweak_id, error = %err, "apply failed, rolling back");
                let steps = undo_all(&self.sys, &entry);
                let complete = steps
                    .iter()
                    .all(|s| !matches!(s.outcome, UndoOutcome::Failed(_)));
                entry.error = Some(err.to_string());
                // If the rollback itself failed, keep the entry "Applied" so
                // the user can retry the undo from the Undo page.
                entry.state = if complete {
                    EntryState::RolledBack
                } else {
                    EntryState::Applied
                };
                entry.updated_at = unix_now();
                if let Err(e) = write_entry(&self.dir, &entry) {
                    tracing::error!(error = %e, "cannot record rollback");
                }
                self.entries.push(entry);
                Err(err)
            }
        }
    }

    /// Undoes an applied entry (newest change first).
    pub fn revert(&mut self, entry_id: &str) -> Result<RevertReport> {
        let idx = self
            .entries
            .iter()
            .position(|e| e.id == entry_id)
            .ok_or_else(|| JournalError::UnknownEntry(entry_id.into()))?;
        if self.entries[idx].state != EntryState::Applied {
            return Err(JournalError::NotApplied(entry_id.into()).into());
        }
        tracing::info!(entry = entry_id, tweak = %self.entries[idx].tweak_id, "reverting");
        let steps = undo_all(&self.sys, &self.entries[idx]);
        let report = RevertReport {
            entry_id: entry_id.into(),
            tweak_id: self.entries[idx].tweak_id.clone(),
            steps,
        };
        if report.is_complete() {
            // Update memory only once the new state is on disk; if the write
            // fails the entry stays Applied and undoing again is harmless.
            let mut updated = self.entries[idx].clone();
            updated.state = EntryState::Reverted;
            updated.updated_at = unix_now();
            write_entry(&self.dir, &updated)?;
            self.entries[idx] = updated;
        }
        // An incomplete revert leaves the entry Applied; undo is idempotent,
        // so the user can simply try again.
        Ok(report)
    }

    /// Undoes the applied entry of `tweak_id`.
    pub fn revert_tweak(&mut self, tweak_id: &str) -> Result<RevertReport> {
        let id = self
            .applied_entry(tweak_id)
            .map(|e| e.id.clone())
            .ok_or_else(|| JournalError::NotApplied(tweak_id.into()))?;
        self.revert(&id)
    }

    /// Undoes every applied entry, newest first. Continues after failures
    /// and reports each entry.
    pub fn revert_all(&mut self) -> Vec<Result<RevertReport>> {
        let ids: Vec<String> = self
            .applied_entries()
            .iter()
            .map(|e| e.id.clone())
            .collect();
        ids.iter().map(|id| self.revert(id)).collect()
    }

    /// Rolls back entries left `InProgress` by an interrupted apply.
    pub fn recover(&mut self) -> Vec<RevertReport> {
        let mut reports = Vec::new();
        for i in 0..self.entries.len() {
            if self.entries[i].state != EntryState::InProgress {
                continue;
            }
            tracing::warn!(entry = %self.entries[i].id, "recovering interrupted apply");
            let steps = undo_all(&self.sys, &self.entries[i]);
            let report = RevertReport {
                entry_id: self.entries[i].id.clone(),
                tweak_id: self.entries[i].tweak_id.clone(),
                steps,
            };
            let entry = &mut self.entries[i];
            entry.state = if report.is_complete() {
                EntryState::RolledBack
            } else {
                EntryState::Applied
            };
            entry.error = Some("interrupted; rolled back at start-up".into());
            entry.updated_at = unix_now();
            if let Err(e) = write_entry(&self.dir, entry) {
                tracing::error!(error = %e, "cannot record recovery");
            }
            reports.push(report);
        }
        reports
    }
}

/// Records and performs changes for one tweak. Every method skips the write
/// (and records nothing) if the system already has the desired state.
pub struct Transaction<'a> {
    dir: &'a Path,
    sys: &'a System,
    entry: Entry,
}

impl Transaction<'_> {
    /// Read-only access to the system for decisions inside `apply`.
    pub fn system(&self) -> &System {
        self.sys
    }

    pub fn changes(&self) -> &[Change] {
        &self.entry.changes
    }

    /// Appends `change` to the entry and persists it. Nothing may be changed
    /// on the system before this returns `Ok`.
    fn record(&mut self, change: Change) -> Result<()> {
        self.entry.changes.push(change);
        self.entry.updated_at = unix_now();
        if let Err(e) = write_entry(self.dir, &self.entry) {
            // Not on disk => must not be performed => not part of the entry.
            self.entry.changes.pop();
            return Err(e);
        }
        Ok(())
    }

    fn log(change: &Change) {
        tracing::info!(change = %change.describe(), "system change");
    }

    pub fn set_registry(&mut self, key: &RegKey, name: &str, value: RegValue) -> Result<()> {
        let reg = &self.sys.registry;
        let before = reg.get_value(key, name)?;
        if before.as_ref() == Some(&value) {
            return Ok(());
        }
        let change = Change::RegistryValue {
            key: key.clone(),
            name: name.into(),
            key_existed: reg.key_exists(key)?,
            before,
            after: Some(value.clone()),
        };
        self.record(change.clone())?;
        reg.set_value(key, name, &value)?;
        Self::log(&change);
        Ok(())
    }

    pub fn delete_registry(&mut self, key: &RegKey, name: &str) -> Result<()> {
        let reg = &self.sys.registry;
        let before = reg.get_value(key, name)?;
        if before.is_none() {
            return Ok(());
        }
        let change = Change::RegistryValue {
            key: key.clone(),
            name: name.into(),
            key_existed: true,
            before,
            after: None,
        };
        self.record(change.clone())?;
        reg.delete_value(key, name)?;
        Self::log(&change);
        Ok(())
    }

    pub fn set_service_config(&mut self, service: &str, config: ServiceConfig) -> Result<()> {
        let before = self
            .sys
            .services
            .config(service)?
            .ok_or_else(|| SysError::NotFound {
                target: service.into(),
            })?;
        if before == config {
            return Ok(());
        }
        let change = Change::ServiceConfig {
            service: service.into(),
            before,
            after: config,
        };
        self.record(change.clone())?;
        self.sys.services.set_config(service, &config)?;
        Self::log(&change);
        Ok(())
    }

    pub fn stop_service(&mut self, service: &str) -> Result<()> {
        let state = self.sys.services.state(service)?;
        if state == ServiceState::Stopped {
            return Ok(());
        }
        let change = Change::ServiceStopped {
            service: service.into(),
            was_running: state == ServiceState::Running,
        };
        self.record(change.clone())?;
        self.sys.services.stop(service)?;
        Self::log(&change);
        Ok(())
    }

    pub fn set_task_enabled(&mut self, path: &str, enabled: bool) -> Result<()> {
        let before = self
            .sys
            .tasks
            .is_enabled(path)?
            .ok_or_else(|| SysError::NotFound {
                target: path.into(),
            })?;
        if before == enabled {
            return Ok(());
        }
        let change = Change::TaskEnabled {
            path: path.into(),
            before,
            after: enabled,
        };
        self.record(change.clone())?;
        self.sys.tasks.set_enabled(path, enabled)?;
        Self::log(&change);
        Ok(())
    }

    /// Creates a scheduled task (refused if one with that name exists, so
    /// undo can never delete something the app did not create).
    pub fn register_task(&mut self, name: &str, xml: &str) -> Result<()> {
        if self.sys.tasks.is_enabled(name)?.is_some() {
            return Err(SysError::InvalidData {
                target: name.into(),
                message: "a task with this name already exists".into(),
            }
            .into());
        }
        let change = Change::TaskRegistered { name: name.into() };
        self.record(change.clone())?;
        self.sys.tasks.register_xml(name, xml)?;
        Self::log(&change);
        Ok(())
    }

    pub fn set_ui_effect(&mut self, effect: UiEffect, on: bool) -> Result<()> {
        let before = self.sys.ui.get(effect)?;
        if before == on {
            return Ok(());
        }
        let change = Change::UiEffect {
            effect,
            before,
            after: on,
        };
        self.record(change.clone())?;
        self.sys.ui.set(effect, on)?;
        Self::log(&change);
        Ok(())
    }

    pub fn set_active_power_scheme(&mut self, guid: Guid) -> Result<()> {
        let before = self.sys.power.active_scheme()?;
        if before == guid {
            return Ok(());
        }
        let change = Change::PowerActiveScheme {
            before,
            after: guid,
        };
        self.record(change.clone())?;
        self.sys.power.set_active_scheme(guid)?;
        Self::log(&change);
        Ok(())
    }

    /// Duplicates a power scheme and returns the new GUID.
    pub fn duplicate_power_scheme(&mut self, source: Guid) -> Result<Guid> {
        self.record(Change::PowerSchemeDuplicated {
            source,
            created: None,
        })?;
        let created = self.sys.power.duplicate_scheme(source)?;
        // Fill in the GUID so undo can delete the scheme.
        if let Some(Change::PowerSchemeDuplicated { created: slot, .. }) =
            self.entry.changes.last_mut()
        {
            *slot = Some(created);
        }
        if let Err(e) = write_entry(self.dir, &self.entry) {
            // Without the GUID on disk we could not undo later: undo now.
            let _ = self.sys.power.delete_scheme(created);
            return Err(e);
        }
        Self::log(&Change::PowerSchemeDuplicated {
            source,
            created: Some(created),
        });
        Ok(created)
    }
}

/// Undoes every change of `entry`, newest first. Never stops early.
///
/// Restarting stopped services is deferred to the end: a tweak typically
/// disables a service and then stops it, so in reverse order the stop would
/// be undone while the service is still disabled.
fn undo_all(sys: &System, entry: &Entry) -> Vec<UndoStep> {
    let (restarts, others): (Vec<&Change>, Vec<&Change>) = entry
        .changes
        .iter()
        .rev()
        .partition(|c| matches!(c, Change::ServiceStopped { .. }));
    others
        .into_iter()
        .chain(restarts)
        .map(|change| {
            let outcome = undo_one(sys, change).unwrap_or_else(|e| UndoOutcome::Failed(e.to_string()));
            match &outcome {
                UndoOutcome::Failed(e) => {
                    tracing::error!(change = %change.describe(), error = %e, "undo failed")
                }
                UndoOutcome::RestoredAfterDrift { found } => {
                    tracing::warn!(change = %change.describe(), %found, "value had changed since; restored original")
                }
                other => tracing::info!(change = %change.describe(), outcome = ?other, "undone"),
            }
            UndoStep {
                change: change.clone(),
                outcome,
            }
        })
        .collect()
}

fn undo_one(sys: &System, change: &Change) -> Result<UndoOutcome> {
    Ok(match change {
        Change::RegistryValue {
            key,
            name,
            key_existed,
            before,
            after,
        } => {
            let current = sys.registry.get_value(key, name)?;
            if &current == before {
                if !key_existed {
                    sys.registry.delete_key_if_empty(key)?;
                }
                return Ok(UndoOutcome::AlreadyOriginal);
            }
            match before {
                Some(v) => sys.registry.set_value(key, name, v)?,
                None => sys.registry.delete_value(key, name)?,
            }
            if !key_existed {
                sys.registry.delete_key_if_empty(key)?;
            }
            drift(&current, after, |v| {
                v.as_ref()
                    .map_or_else(|| "(absent)".into(), ToString::to_string)
            })
        }
        Change::ServiceConfig {
            service,
            before,
            after,
        } => {
            let Some(current) = sys.services.config(service)? else {
                // Uninstalled since: nothing left to restore.
                return Ok(UndoOutcome::AlreadyOriginal);
            };
            if current == *before {
                return Ok(UndoOutcome::AlreadyOriginal);
            }
            sys.services.set_config(service, before)?;
            drift(&current, after, |c| format!("{c:?}"))
        }
        Change::ServiceStopped {
            service,
            was_running,
        } => {
            if *was_running && sys.services.state(service)? != ServiceState::Running {
                // Runs after all configuration changes have been undone (see
                // `undo_all`). If the service is still disabled (by the user
                // or another tool), starting it is impossible: leave it.
                let startable = sys
                    .services
                    .config(service)?
                    .is_some_and(|c| c.start_type != crate::sys::services::StartType::Disabled);
                if startable {
                    sys.services.start(service)?;
                    UndoOutcome::Restored
                } else {
                    UndoOutcome::AlreadyOriginal
                }
            } else {
                UndoOutcome::AlreadyOriginal
            }
        }
        Change::TaskEnabled {
            path,
            before,
            after,
        } => {
            let Some(current) = sys.tasks.is_enabled(path)? else {
                return Ok(UndoOutcome::AlreadyOriginal);
            };
            if current == *before {
                return Ok(UndoOutcome::AlreadyOriginal);
            }
            sys.tasks.set_enabled(path, *before)?;
            drift(&current, after, |b| b.to_string())
        }
        Change::PowerActiveScheme { before, after } => {
            let current = sys.power.active_scheme()?;
            if current == *before {
                return Ok(UndoOutcome::AlreadyOriginal);
            }
            sys.power.set_active_scheme(*before)?;
            drift(&current, after, ToString::to_string)
        }
        Change::UiEffect {
            effect,
            before,
            after,
        } => {
            let current = sys.ui.get(*effect)?;
            if current == *before {
                return Ok(UndoOutcome::AlreadyOriginal);
            }
            sys.ui.set(*effect, *before)?;
            drift(&current, after, |b| b.to_string())
        }
        Change::TaskRegistered { name } => {
            if sys.tasks.is_enabled(name)?.is_some() {
                sys.tasks.delete(name)?;
                UndoOutcome::Restored
            } else {
                UndoOutcome::AlreadyOriginal
            }
        }
        Change::PowerSchemeDuplicated { created, .. } => match created {
            Some(guid) if sys.power.list_schemes()?.iter().any(|s| s.guid == *guid) => {
                sys.power.delete_scheme(*guid)?;
                UndoOutcome::Restored
            }
            _ => UndoOutcome::AlreadyOriginal,
        },
    })
}

fn drift<T: PartialEq>(
    current: &T,
    expected_after: &T,
    show: impl Fn(&T) -> String,
) -> UndoOutcome {
    if current == expected_after {
        UndoOutcome::Restored
    } else {
        UndoOutcome::RestoredAfterDrift {
            found: show(current),
        }
    }
}

/// Atomically replaces the entry file: write a temp file, flush it to disk,
/// rename over the old one.
fn write_entry(dir: &Path, entry: &Entry) -> Result<()> {
    use std::io::Write;
    let path = dir.join(format!("{}.json", entry.id));
    let tmp = dir.join(format!("{}.json.tmp", entry.id));
    let json = serde_json::to_vec_pretty(entry).map_err(|source| CoreError::Json {
        path: path.clone(),
        source,
    })?;
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        CoreError::io(&path, e)
    })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn unix_now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}
