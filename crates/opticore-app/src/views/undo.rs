use std::cell::RefCell;
use std::time::{SystemTime, UNIX_EPOCH};

use opticore_core::APP_NAME;
use opticore_core::i18n::{tr, tr_fmt};
use opticore_core::journal::{Entry, EntryState};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui::{JournalRow, MainWindow, UndoData};
use crate::worker::UndoOutcome;

thread_local! {
    static LAST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static HISTORY: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// Human-readable name of a journal entry.
pub fn title(e: &Entry) -> String {
    if e.tweak_id.starts_with("startup.") {
        return tr_fmt(
            "undo.startup",
            &[("name", e.label.as_deref().unwrap_or(&e.tweak_id))],
        );
    }
    if let Some(t) = opticore_core::tweaks::find(&e.tweak_id) {
        return t.name();
    }
    e.label
        .clone()
        .unwrap_or_else(|| tr_fmt("undo.unknown_tweak", &[("id", &e.tweak_id)]))
}

fn ago(ts: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let d = now.saturating_sub(ts);
    if d < 60 {
        tr("undo.just_now")
    } else if d < 3600 {
        tr_fmt("undo.minutes", &[("n", &(d / 60).to_string())])
    } else if d < 86_400 {
        tr_fmt("undo.hours", &[("n", &(d / 3600).to_string())])
    } else {
        tr_fmt("undo.days", &[("n", &(d / 86_400).to_string())])
    }
}

pub fn show(
    ui: &MainWindow,
    entries: Vec<Entry>,
    history: Vec<Entry>,
    outcome: Option<UndoOutcome>,
) {
    LAST.with(|l| *l.borrow_mut() = entries);
    HISTORY.with(|h| *h.borrow_mut() = history);
    rerender(ui);
    let d = ui.global::<UndoData>();
    if let Some(o) = outcome {
        let text = match o {
            UndoOutcome::One { title, report } if report.is_complete() => {
                let drift = report.drifted().count();
                if drift > 0 {
                    tr_fmt(
                        "undo.reverted_drift",
                        &[("name", &title), ("count", &drift.to_string())],
                    )
                } else {
                    tr_fmt("undo.reverted", &[("name", &title)])
                }
            }
            UndoOutcome::One { title, .. } => tr_fmt("undo.failed", &[("name", &title)]),
            UndoOutcome::All { failed: 0 } => tr("undo.all_done"),
            UndoOutcome::All { failed } => {
                tr_fmt("undo.all_partial", &[("failed", &failed.to_string())])
            }
            UndoOutcome::Error(e) => e,
        };
        d.set_message(text.into());
    }
    d.set_busy(false);
}

fn to_row(e: &Entry) -> JournalRow {
    let state = match e.state {
        EntryState::Applied => String::new(),
        EntryState::Reverted => tr("undo.state_reverted"),
        EntryState::RolledBack => tr("undo.state_rolled_back"),
        EntryState::InProgress => tr("undo.state_in_progress"),
    };
    JournalRow {
        id: e.id.clone().into(),
        title: title(e).into(),
        when: ago(e.updated_at).into(),
        changes: if state.is_empty() {
            tr_fmt("undo.changes", &[("count", &e.changes.len().to_string())]).into()
        } else {
            state.into()
        },
        details: details(e).into(),
    }
}

fn details(e: &Entry) -> String {
    let mut lines: Vec<String> = e
        .changes
        .iter()
        .map(opticore_core::journal::Change::describe)
        .collect();
    if let Some(err) = &e.error {
        lines.push(err.clone());
    }
    lines.join("\n")
}

pub fn rerender(ui: &MainWindow) {
    let history: Vec<JournalRow> = HISTORY.with(|h| h.borrow().iter().map(to_row).collect());
    ui.global::<UndoData>()
        .set_history(ModelRc::new(VecModel::from(history)));
    let rows: Vec<JournalRow> = LAST.with(|l| {
        l.borrow()
            .iter()
            .map(|e| JournalRow {
                id: e.id.clone().into(),
                title: title(e).into(),
                when: ago(e.created_at).into(),
                changes: tr_fmt("undo.changes", &[("count", &e.changes.len().to_string())]).into(),
                details: e
                    .changes
                    .iter()
                    .map(opticore_core::journal::Change::describe)
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into(),
            })
            .collect()
    });
    let d = ui.global::<UndoData>();
    d.set_rows(ModelRc::new(VecModel::from(rows)));
}

/// Number of applied entries currently listed.
pub fn count() -> usize {
    LAST.with(|l| l.borrow().len())
}

pub fn app_name() -> &'static str {
    APP_NAME
}
