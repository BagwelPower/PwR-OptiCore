use std::cell::RefCell;
use std::time::{SystemTime, UNIX_EPOCH};

use opticore_core::apps::RemovedApp;
use opticore_core::i18n::{tr, tr_fmt};
use opticore_core::sys::apps::InstalledApp;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui::{AppRow, AppsData, MainWindow, RemovedRow};

#[derive(Default)]
struct State {
    listed: bool,
    apps: Vec<InstalledApp>,
    selected: Vec<bool>,
    removed: Vec<RemovedApp>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub enum Outcome {
    Removed {
        ok: usize,
        failed: Vec<(String, String)>,
    },
    Error(String),
}

pub fn set_available(ui: &MainWindow, available: bool) {
    let d = ui.global::<AppsData>();
    d.set_available(available);
    if !available {
        d.set_unavailable_reason(tr("support.other_user").into());
    }
}

pub fn show(
    ui: &MainWindow,
    apps: Option<Vec<InstalledApp>>,
    removed: Vec<RemovedApp>,
    outcome: Option<Outcome>,
) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(apps) = apps {
            s.selected = vec![false; apps.len()];
            s.apps = apps;
            s.listed = true;
        }
        s.removed = removed;
    });
    rerender(ui);
    let d = ui.global::<AppsData>();
    if let Some(o) = outcome {
        let text = match o {
            Outcome::Removed { ok, failed } if failed.is_empty() => {
                tr_fmt("apps.removed", &[("count", &ok.to_string())])
            }
            Outcome::Removed { ok, failed } => {
                let list = failed
                    .iter()
                    .map(|(n, e)| format!("{n} ({e})"))
                    .collect::<Vec<_>>()
                    .join("; ");
                tr_fmt(
                    "apps.removed_partial",
                    &[("count", &ok.to_string()), ("list", &list)],
                )
            }
            Outcome::Error(e) => e,
        };
        d.set_result(text.into());
    }
    d.set_busy(false);
}

pub fn select(ui: &MainWindow, index: usize, on: bool) {
    STATE.with(|s| {
        if let Some(v) = s.borrow_mut().selected.get_mut(index) {
            *v = on;
        }
    });
    rerender(ui);
}

/// Selected apps (full names and display names).
pub fn selection() -> Vec<InstalledApp> {
    STATE.with(|s| {
        let s = s.borrow();
        s.apps
            .iter()
            .zip(&s.selected)
            .filter(|(_, on)| **on)
            .map(|(a, _)| a.clone())
            .collect()
    })
}

fn ago(ts: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = now.saturating_sub(ts) / 86_400;
    if days == 0 {
        tr("undo.just_now")
    } else {
        tr_fmt("undo.days", &[("n", &days.to_string())])
    }
}

pub fn rerender(ui: &MainWindow) {
    let d = ui.global::<AppsData>();
    if !d.get_available() {
        d.set_unavailable_reason(tr("support.other_user").into());
    }
    STATE.with(|s| {
        let s = s.borrow();
        let rows: Vec<AppRow> = s
            .apps
            .iter()
            .enumerate()
            .map(|(i, a)| AppRow {
                index: i as i32,
                name: if a.display_name.is_empty() {
                    a.name.clone()
                } else {
                    a.display_name.clone()
                }
                .into(),
                package: a.name.clone().into(),
                selected: s.selected.get(i).copied().unwrap_or(false),
            })
            .collect();
        let removed: Vec<RemovedRow> = s
            .removed
            .iter()
            .rev()
            .map(|r| RemovedRow {
                name: if r.display_name.is_empty() {
                    r.name.clone()
                } else {
                    r.display_name.clone()
                }
                .into(),
                family: r.family.clone().into(),
                when: ago(r.removed_at).into(),
            })
            .collect();
        d.set_listed(s.listed);
        d.set_rows(ModelRc::new(VecModel::from(rows)));
        d.set_removed(ModelRc::new(VecModel::from(removed)));
        d.set_any_selected(s.selected.iter().any(|v| *v));
    });
}
