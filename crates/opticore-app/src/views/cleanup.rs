use std::cell::RefCell;

use opticore_core::cleanup::{CleanupResult, CleanupTarget, TargetScan};
use opticore_core::format;
use opticore_core::i18n::{self, tr, tr_fmt};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui::{CleanupData, CleanupRow, MainWindow};

#[derive(Default)]
struct State {
    scans: Vec<TargetScan>,
    selected: Vec<bool>,
    result: Option<CleanupResult>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn show_scan(ui: &MainWindow, scans: Vec<TargetScan>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        // Everything with something to delete is pre-selected.
        s.selected = scans
            .iter()
            .map(|t| t.item_count > 0 && t.target.is_some_and(|t| t.preselected()))
            .collect();
        s.scans = scans;
        s.result = None;
    });
    rerender(ui);
    ui.global::<CleanupData>().set_result("".into());
}

pub fn show_result(ui: &MainWindow, scans: Vec<TargetScan>, result: CleanupResult) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.selected = vec![false; scans.len()];
        s.scans = scans;
        s.result = Some(result);
    });
    rerender(ui);
}

pub fn select(ui: &MainWindow, index: usize, on: bool) {
    STATE.with(|s| {
        if let Some(v) = s.borrow_mut().selected.get_mut(index) {
            *v = on;
        }
    });
    rerender(ui);
}

/// Targets currently selected, and their total size.
pub fn selection() -> (Vec<CleanupTarget>, u64) {
    STATE.with(|s| {
        let s = s.borrow();
        let mut targets = Vec::new();
        let mut bytes = 0;
        for (scan, sel) in s.scans.iter().zip(&s.selected) {
            if *sel && let Some(t) = scan.target {
                targets.push(t);
                bytes += scan.total_bytes;
            }
        }
        (targets, bytes)
    })
}

pub fn rerender(ui: &MainWindow) {
    let lang = i18n::language();
    let d = ui.global::<CleanupData>();
    STATE.with(|s| {
        let s = s.borrow();
        if s.scans.is_empty() {
            return;
        }
        let rows: Vec<CleanupRow> = s
            .scans
            .iter()
            .enumerate()
            .filter_map(|(i, scan)| {
                let t = scan.target?;
                let mut notes = Vec::new();
                if scan.skipped_recent > 0 {
                    notes.push(tr_fmt(
                        "cleanup.recent_note",
                        &[("count", &scan.skipped_recent.to_string())],
                    ));
                }
                if !scan.skipped_open.is_empty() {
                    let names = scan
                        .skipped_open
                        .iter()
                        .map(|e| browser_name(e))
                        .collect::<Vec<_>>()
                        .join(", ");
                    notes.push(tr_fmt("cleanup.skipped_open", &[("names", &names)]));
                }
                for p in &scan.problems {
                    notes.push(tr_fmt("cleanup.problem", &[("problem", p)]));
                }
                Some(CleanupRow {
                    index: i as i32,
                    name: tr(t.name_key()).into(),
                    description: tr(t.description_key()).into(),
                    size: format::bytes(lang, scan.total_bytes).into(),
                    files: tr_fmt("cleanup.files", &[("count", &scan.item_count.to_string())])
                        .into(),
                    note: notes.join(" ").into(),
                    selected: s.selected.get(i).copied().unwrap_or(false),
                    empty: scan.item_count == 0,
                })
            })
            .collect();
        d.set_rows(ModelRc::new(VecModel::from(rows)));
        d.set_scanned(true);

        if let Some(r) = &s.result {
            let mut parts = vec![tr_fmt(
                "cleanup.result",
                &[
                    ("files", &r.deleted_files.to_string()),
                    ("size", &format::bytes(lang, r.deleted_bytes)),
                ],
            )];
            if r.skipped_locked > 0 {
                parts.push(tr_fmt(
                    "cleanup.result_locked",
                    &[("count", &r.skipped_locked.to_string())],
                ));
            }
            if r.skipped_changed > 0 {
                parts.push(tr_fmt(
                    "cleanup.result_changed",
                    &[("count", &r.skipped_changed.to_string())],
                ));
            }
            d.set_result(parts.join(" ").into());
        }
    });
    let (targets, bytes) = selection();
    d.set_anything_selected(!targets.is_empty() && bytes > 0);
    d.set_total(tr_fmt("cleanup.total", &[("size", &format::bytes(lang, bytes))]).into());
    d.set_busy(false);
}

fn browser_name(exe: &str) -> &str {
    match exe {
        "chrome.exe" => "Chrome",
        "msedge.exe" => "Edge",
        "brave.exe" => "Brave",
        "firefox.exe" => "Firefox",
        other => other,
    }
}
