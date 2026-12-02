//! Background thread for everything slow (measurements, applying changes,
//! cleanup). The UI thread only sends jobs and receives results through
//! `slint::Weak::upgrade_in_event_loop`, so it never blocks.
//!
//! The worker owns the journal: every system change goes through this one
//! thread, so two changes can never race.

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::SystemTime;

use opticore_core::batch::{BatchEvent, BatchOptions, apply_batch};
use opticore_core::cleanup::{self, CleanupResult, CleanupRoots, CleanupTarget, TargetScan};
use opticore_core::journal::{Entry, Journal, RevertReport};
use opticore_core::metrics;
use opticore_core::os::OsInfo;
use opticore_core::report::{self, Baseline};
use opticore_core::startup::{self, StartupFolders, StartupItem};
use opticore_core::sys::System;

use crate::ui::MainWindow;
use crate::views;

pub enum Job {
    Analyze,
    ScanStartup,
    SetStartup {
        id: String,
        enabled: bool,
    },
    ScanCleanup,
    Clean {
        targets: Vec<CleanupTarget>,
    },
    ListJournal,
    Revert {
        entry_id: String,
    },
    RevertAll,
    ListTweaks,
    ApplyTweak {
        id: String,
    },
    RevertTweak {
        id: String,
    },
    SaveBaseline,
    ClearBaseline,
    ApplyProfile {
        ids: Vec<String>,
        restore_point: bool,
    },
    ListApps,
    Diagnostics {
        path: PathBuf,
        extra: Vec<(String, String)>,
    },
    RemoveApps {
        full_names: Vec<String>,
    },
    ShowRemovedApps,
}

pub struct Context {
    pub system: System,
    pub os: Option<OsInfo>,
    /// Running as another administrator than the signed-in user.
    pub other_user: bool,
    pub journal_dir: PathBuf,
    pub baseline_file: PathBuf,
    pub removed_apps_file: PathBuf,
    pub log_file: PathBuf,
    pub restore_state_file: PathBuf,
}

pub struct Worker {
    tx: Sender<Job>,
}

/// Outcome of an undo, for the message shown to the user.
pub enum UndoOutcome {
    One { title: String, report: RevertReport },
    All { failed: usize },
    Error(String),
}

struct State {
    ctx: Context,
    ui: slint::Weak<MainWindow>,
    journal: Option<Journal>,
    startup: Vec<StartupItem>,
    autostart: Vec<opticore_core::autostart::Item>,
    scans: Vec<TargetScan>,
}

impl Worker {
    pub fn spawn(ui: slint::Weak<MainWindow>, ctx: Context) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("worker".into())
            .spawn(move || {
                let journal = match Journal::open(&ctx.journal_dir, ctx.system.clone()) {
                    Ok(j) => Some(j),
                    Err(e) => {
                        tracing::error!(error = %e, "cannot open journal in worker");
                        None
                    }
                };
                let mut state = State {
                    ctx,
                    ui,
                    journal,
                    startup: Vec::new(),
                    autostart: Vec::new(),
                    scans: Vec::new(),
                };
                for job in rx {
                    state.run(job);
                }
                tracing::debug!("worker stopped");
            })?;
        Ok(Self { tx })
    }

    pub fn send(&self, job: Job) {
        if self.tx.send(job).is_err() {
            tracing::error!("worker thread is gone");
        }
    }
}

impl State {
    fn post(&self, f: impl FnOnce(MainWindow) + Send + 'static) {
        let _ = self.ui.upgrade_in_event_loop(f);
    }

    fn run(&mut self, job: Job) {
        match job {
            Job::Analyze => self.analyze(),
            Job::SaveBaseline => {
                let report = self.measure();
                let baseline = Baseline {
                    snapshot: report.snapshot,
                    applied: Vec::new(),
                };
                if let Err(e) = baseline.save(&self.ctx.baseline_file) {
                    tracing::error!(error = %e, "cannot save baseline");
                }
                self.analyze();
            }
            Job::ClearBaseline => {
                Baseline::delete(&self.ctx.baseline_file);
                self.analyze();
            }
            Job::ApplyProfile { ids, restore_point } => self.apply_profile(ids, restore_point),
            Job::Diagnostics { path, extra } => {
                let report = self.measure();
                let extra: Vec<(&str, String)> =
                    extra.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                let text = opticore_core::diagnostics::build(
                    Some(&report),
                    self.journal.as_ref(),
                    &self.ctx.log_file,
                    &extra,
                );
                let msg = match std::fs::write(&path, text) {
                    Ok(()) => opticore_core::i18n::tr_fmt(
                        "diagnostics.saved",
                        &[("path", &path.display().to_string())],
                    ),
                    Err(e) => opticore_core::i18n::tr_fmt(
                        "diagnostics.failed",
                        &[("error", &e.to_string())],
                    ),
                };
                tracing::info!(path = %path.display(), "diagnostic report written");
                self.post(move |ui| {
                    use slint::ComponentHandle;
                    ui.global::<crate::ui::AppState>()
                        .set_settings_message(msg.into());
                });
            }
            Job::ShowRemovedApps => {
                let removed = opticore_core::apps::load_removed(&self.ctx.removed_apps_file);
                self.post(move |ui| views::apps::show(&ui, None, removed, None));
            }
            Job::ListApps => {
                let (apps, outcome) = match opticore_core::apps::removable(&self.ctx.system) {
                    Ok(a) => (Some(a), None),
                    Err(e) => (None, Some(views::apps::Outcome::Error(e.to_string()))),
                };
                let removed = opticore_core::apps::load_removed(&self.ctx.removed_apps_file);
                self.post(move |ui| views::apps::show(&ui, apps, removed, outcome));
            }
            Job::RemoveApps { full_names } => {
                let current = opticore_core::apps::removable(&self.ctx.system).unwrap_or_default();
                let mut ok = 0;
                let mut failed = Vec::new();
                for app in current.iter().filter(|a| full_names.contains(&a.full_name)) {
                    match opticore_core::apps::remove(
                        &self.ctx.system,
                        app,
                        &self.ctx.removed_apps_file,
                    ) {
                        Ok(()) => ok += 1,
                        Err(e) => failed.push((app.display_name.clone(), e.to_string())),
                    }
                }
                let apps = opticore_core::apps::removable(&self.ctx.system).ok();
                let removed = opticore_core::apps::load_removed(&self.ctx.removed_apps_file);
                self.post(move |ui| {
                    views::apps::show(
                        &ui,
                        apps,
                        removed,
                        Some(views::apps::Outcome::Removed { ok, failed }),
                    )
                });
            }
            Job::ScanStartup => {
                self.rescan_startup();
                self.post_startup(None);
            }
            Job::SetStartup { id, enabled }
                if id.starts_with("task.") || id.starts_with("svc.") =>
            {
                let message = match (
                    self.autostart.iter().find(|i| i.id == id).cloned(),
                    self.journal.as_mut(),
                ) {
                    (Some(item), Some(journal)) => {
                        match opticore_core::autostart::set_enabled(journal, &item, enabled) {
                            Ok(()) => views::startup::Message::Changed {
                                name: item.name,
                                enabled,
                            },
                            Err(e) => views::startup::Message::Error {
                                name: item.name,
                                error: e.to_string(),
                            },
                        }
                    }
                    (None, _) => views::startup::Message::Error {
                        name: id,
                        error: "item no longer exists".into(),
                    },
                    (_, None) => views::startup::Message::Error {
                        name: id,
                        error: "journal unavailable".into(),
                    },
                };
                self.rescan_startup();
                self.post_startup(Some(message));
                self.post_journal(None);
            }
            Job::SetStartup { id, enabled } => {
                let message = match (
                    self.startup.iter().find(|i| i.id == id).cloned(),
                    self.journal.as_mut(),
                ) {
                    (Some(item), Some(journal)) => {
                        match startup::set_enabled(journal, &item, enabled) {
                            Ok(()) => views::startup::Message::Changed {
                                name: item.name,
                                enabled,
                            },
                            Err(e) => views::startup::Message::Error {
                                name: item.name,
                                error: e.to_string(),
                            },
                        }
                    }
                    (None, _) => views::startup::Message::Error {
                        name: id,
                        error: "item no longer exists".into(),
                    },
                    (_, None) => views::startup::Message::Error {
                        name: id,
                        error: "journal unavailable".into(),
                    },
                };
                self.rescan_startup();
                self.post_startup(Some(message));
                self.post_journal(None);
            }
            Job::ScanCleanup => {
                let roots = self.cleanup_roots();
                let now = SystemTime::now();
                self.scans = CleanupTarget::ALL
                    .iter()
                    .map(|t| cleanup::scan(*t, &roots, now))
                    .collect();
                let scans = self.scans.clone();
                self.post(move |ui| views::cleanup::show_scan(&ui, scans));
            }
            Job::Clean { targets } => {
                let mut total = CleanupResult::default();
                for scan in self
                    .scans
                    .iter()
                    .filter(|s| s.target.is_some_and(|t| targets.contains(&t)))
                {
                    total.add(&cleanup::clean(scan));
                }
                // Rescan so the sizes shown are current.
                let roots = self.cleanup_roots();
                let now = SystemTime::now();
                self.scans = CleanupTarget::ALL
                    .iter()
                    .map(|t| cleanup::scan(*t, &roots, now))
                    .collect();
                let scans = self.scans.clone();
                self.post(move |ui| views::cleanup::show_result(&ui, scans, total));
            }
            Job::ListJournal => self.post_journal(None),
            Job::ListTweaks => self.post_tweaks(None),
            Job::ApplyTweak { id } => {
                let message = match (opticore_core::tweaks::find(&id), self.journal.as_mut()) {
                    (Some(t), Some(j)) => match opticore_core::batch::apply_one(j, t) {
                        Ok(_) => views::tweaks::Message::Applied(t.id()),
                        Err(e) => views::tweaks::Message::ApplyFailed(t.id(), e.to_string()),
                    },
                    _ => {
                        tracing::error!(id, "unknown tweak or no journal");
                        // Still refresh, so the page does not stay busy.
                        self.post_tweaks(None);
                        return;
                    }
                };
                self.post_tweaks(Some(message));
                self.post_journal(None);
            }
            Job::RevertTweak { id } => {
                let message = match (opticore_core::tweaks::find(&id), self.journal.as_mut()) {
                    (Some(t), Some(j)) => match j.revert_tweak(t.id()) {
                        Ok(r) if r.is_complete() => views::tweaks::Message::Reverted(t.id()),
                        Ok(_) => views::tweaks::Message::RevertFailed(t.id(), "see log".into()),
                        Err(e) => views::tweaks::Message::RevertFailed(t.id(), e.to_string()),
                    },
                    _ => {
                        tracing::error!(id, "unknown tweak or no journal");
                        // Still refresh, so the page does not stay busy.
                        self.post_tweaks(None);
                        return;
                    }
                };
                self.post_tweaks(Some(message));
                self.post_journal(None);
            }
            Job::Revert { entry_id } => {
                let outcome = match self.journal.as_mut() {
                    Some(j) => {
                        let title = j
                            .entries()
                            .iter()
                            .find(|e| e.id == entry_id)
                            .map(views::undo::title)
                            .unwrap_or_default();
                        match j.revert(&entry_id) {
                            Ok(report) => UndoOutcome::One { title, report },
                            Err(e) => UndoOutcome::Error(e.to_string()),
                        }
                    }
                    None => UndoOutcome::Error("journal unavailable".into()),
                };
                self.after_undo(outcome);
            }
            Job::RevertAll => {
                let outcome = match self.journal.as_mut() {
                    Some(j) => {
                        let results = j.revert_all();
                        let failed = results
                            .iter()
                            .filter(|r| r.as_ref().map_or(true, |r| !r.is_complete()))
                            .count();
                        UndoOutcome::All { failed }
                    }
                    None => UndoOutcome::Error("journal unavailable".into()),
                };
                self.after_undo(outcome);
            }
        }
    }

    /// Hardware and usage figures plus the current startup count.
    fn measure(&mut self) -> metrics::SystemReport {
        self.rescan_startup();
        let enabled = self.startup.iter().filter(|i| i.enabled).count();
        metrics::collect(&self.ctx.system, self.ctx.os.clone(), Some(enabled))
    }

    fn analyze(&mut self) {
        let report = self.measure();
        let exes: Vec<String> = self
            .startup
            .iter()
            .filter(|i| i.enabled)
            .filter_map(|i| i.target.as_ref())
            .filter_map(|t| {
                t.to_string_lossy()
                    .rsplit(['\\', '/'])
                    .next()
                    .map(str::to_owned)
            })
            .collect();
        let comparison =
            Baseline::load(&self.ctx.baseline_file).map(|b| report::compare(&b, &report.snapshot));
        let disks = opticore_core::sys::storage::physical_disks().unwrap_or_else(|e| {
            tracing::warn!(error = %e, "cannot read disk health");
            Vec::new()
        });
        let findings = opticore_core::health::check(&opticore_core::health::Facts {
            report: &report,
            disks: &disks,
            active_scheme: self.ctx.system.power.active_scheme().ok(),
            enabled_startup: Some(self.startup.iter().filter(|i| i.enabled).count()),
        });
        self.post(move |ui| {
            views::overview::set_startup_exes(exes);
            views::overview::show(&ui, report, comparison, findings);
        });
        self.post_startup(None);
    }

    fn apply_profile(&mut self, ids: Vec<String>, restore_point: bool) {
        let Some(os) = self.ctx.os.clone() else {
            return;
        };
        let selected: Vec<&'static dyn opticore_core::tweak::Tweak> = ids
            .iter()
            .filter_map(|id| opticore_core::tweaks::find(id))
            .collect();

        // Starting point for the before/after report.
        let snapshot = self.measure().snapshot;
        let baseline = Baseline {
            snapshot,
            applied: ids.clone(),
        };
        if let Err(e) = baseline.save(&self.ctx.baseline_file) {
            tracing::warn!(error = %e, "cannot save baseline");
        }

        let options = BatchOptions {
            restore_point: restore_point.then(|| self.ctx.restore_state_file.clone()),
            description: format!(
                "{} – {}",
                opticore_core::APP_NAME,
                opticore_core::APP_VERSION
            ),
        };
        let ui = self.ui.clone();
        let report = match self.journal.as_mut() {
            Some(j) => apply_batch(j, &os, &selected, &options, |event| {
                if let BatchEvent::Started {
                    tweak_id,
                    index,
                    total,
                } = event
                {
                    let (id, index, total) = (tweak_id.clone(), *index, *total);
                    let _ = ui.upgrade_in_event_loop(move |ui| {
                        views::profiles::progress(&ui, index, total, &id)
                    });
                }
            }),
            None => return,
        };
        let result = views::profiles::ApplyResult {
            applied: report.applied.len(),
            failed: report.failed.clone(),
            restore: report.restore_point.clone(),
        };
        self.clear_page_messages();
        self.post_tweaks(None);
        self.post_journal(None);
        self.post(move |ui| views::profiles::finished(&ui, result));
        self.analyze();
    }

    /// Drops "applied …" messages on other pages: after an undo or a
    /// profile they would describe a state that no longer holds.
    fn clear_page_messages(&self) {
        self.post(|ui| {
            slint::ComponentHandle::global::<crate::ui::Tweaks>(&ui).set_message("".into());
            slint::ComponentHandle::global::<crate::ui::StartupData>(&ui).set_message("".into());
        });
    }

    fn after_undo(&mut self, outcome: UndoOutcome) {
        self.clear_page_messages();
        self.post_journal(Some(outcome));
        self.post_tweaks(None);
        // Startup switches may have changed.
        self.rescan_startup();
        self.post_startup(None);
    }

    fn post_tweaks(&self, message: Option<views::tweaks::Message>) {
        let os = self
            .ctx
            .os
            .clone()
            .unwrap_or_else(|| OsInfo::sample(0, opticore_core::os::Edition::Other));
        let states: Vec<views::tweaks::TweakState> = opticore_core::tweaks::all()
            .iter()
            .map(|t| {
                let support = if self.ctx.os.is_some()
                    && self.ctx.other_user
                    && t.applies_to_process_user()
                {
                    opticore_core::tweak::Support::Unsupported {
                        reason_key: "support.other_user",
                    }
                } else if self.ctx.os.is_some() {
                    t.support(&os)
                } else {
                    // Without version information nothing is offered.
                    opticore_core::tweak::Support::Unsupported {
                        reason_key: "overview.unknown",
                    }
                };
                views::tweaks::TweakState {
                    id: t.id(),
                    status: t
                        .status(&self.ctx.system)
                        .map_err(|e| tracing::warn!(tweak = t.id(), error = %e, "status failed"))
                        .ok(),
                    applied_by_us: self
                        .journal
                        .as_ref()
                        .is_some_and(|j| j.applied_entry(t.id()).is_some()),
                    support,
                }
            })
            .collect();
        let power = opticore_core::sys::battery::power_source();
        self.post(move |ui| views::tweaks::show(&ui, states, power, message));
    }

    fn cleanup_roots(&self) -> CleanupRoots {
        let mut roots = CleanupRoots::detect();
        if self.ctx.other_user {
            // The Shell API would empty the administrator's bin, not the
            // signed-in user's.
            roots.recycle_bin_drives.clear();
        }
        roots
    }

    fn rescan_startup(&mut self) {
        let folders = StartupFolders::detect();
        let slow = startup::slow_start_records(200);
        self.startup = startup::scan(&self.ctx.system, &folders, &slow);
        let journaled: std::collections::HashSet<String> = self
            .journal
            .as_ref()
            .map(|j| {
                j.applied_entries()
                    .iter()
                    .map(|e| e.tweak_id.clone())
                    .collect()
            })
            .unwrap_or_default();
        self.autostart = opticore_core::autostart::scan(&self.ctx.system, &journaled);
    }

    fn post_startup(&self, message: Option<views::startup::Message>) {
        let items = self.startup.clone();
        let extra = self.autostart.clone();
        self.post(move |ui| views::startup::show(&ui, items, extra, message));
    }

    fn post_journal(&self, outcome: Option<UndoOutcome>) {
        let entries: Vec<Entry> = self
            .journal
            .as_ref()
            .map(|j| j.applied_entries().into_iter().cloned().collect())
            .unwrap_or_default();
        // Finished entries (undone or rolled back), newest first.
        let history: Vec<Entry> = self
            .journal
            .as_ref()
            .map(|j| {
                j.entries()
                    .iter()
                    .rev()
                    .filter(|e| e.state != opticore_core::journal::EntryState::Applied)
                    .take(50)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.post(move |ui| views::undo::show(&ui, entries, history, outcome));
    }
}
