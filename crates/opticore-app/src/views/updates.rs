//! Update check: runs `opticore_core::update::check` on its own thread (it
//! may wait on the network, so neither the UI nor the worker is blocked) and
//! shows the result in the banner and on the Settings page.

use std::cell::RefCell;

use opticore_core::i18n::{tr, tr_fmt};
use opticore_core::update::{self, UpdateInfo};
use opticore_core::{APP_NAME, APP_VERSION};
use slint::ComponentHandle;

use crate::ui::{AppState, MainWindow};

#[derive(Clone)]
enum State {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Failed(String),
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::Idle) };
}

/// Starts a check. `silent`: at start-up, failures (e.g. offline) are only
/// logged and "up to date" is not announced.
pub fn start(ui: &MainWindow, silent: bool) {
    if STATE.with(|s| matches!(*s.borrow(), State::Checking)) {
        return;
    }
    set(ui, State::Checking, silent);
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            let result = update::check();
            if let Err(e) = &result {
                tracing::warn!(error = %e, "update check failed");
            }
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let state = match result {
                    Ok(Some(info)) => State::Available(info),
                    Ok(None) => State::UpToDate,
                    Err(e) => State::Failed(e),
                };
                set(&ui, state, silent);
            });
        });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "cannot start the update check");
        set(ui, State::Failed(e.to_string()), silent);
    }
}

fn set(ui: &MainWindow, state: State, silent: bool) {
    // A silent check leaves no trace in Settings unless it found something.
    let shown = match (&state, silent) {
        (State::Available(_), _) | (_, false) => state,
        (State::Checking, true) => State::Checking,
        (_, true) => State::Idle,
    };
    STATE.with(|s| *s.borrow_mut() = shown);
    rerender(ui);
}

pub fn rerender(ui: &MainWindow) {
    let state = STATE.with(|s| s.borrow().clone());
    let a = ui.global::<AppState>();
    a.set_update_checking(matches!(state, State::Checking));
    let status = match &state {
        State::Idle => String::new(),
        State::Checking => tr("update.checking"),
        State::UpToDate => tr_fmt(
            "update.up_to_date",
            &[("app", APP_NAME), ("version", APP_VERSION)],
        ),
        State::Available(i) => tr_fmt("update.available", &[("version", &i.version)]),
        State::Failed(e) => tr_fmt("update.failed", &[("error", e)]),
    };
    a.set_update_status(status.into());
    let version = match &state {
        State::Available(i) => i.version.clone(),
        _ => String::new(),
    };
    if a.get_update_version() != version.as_str() {
        a.set_update_dismissed(false);
    }
    a.set_update_version(version.into());
}

/// Opens the installer link (or the release page) in the default browser.
pub fn open(ui: &MainWindow) {
    let Some(info) = STATE.with(|s| match &*s.borrow() {
        State::Available(i) => Some(i.clone()),
        _ => None,
    }) else {
        return;
    };
    let url = match &info.installer_url {
        Some(u) => u.clone(),
        None => {
            ui.global::<AppState>()
                .set_update_status(tr("update.no_installer").into());
            info.page_url.clone()
        }
    };
    tracing::info!(%url, "opening update download");
    crate::open_url(&url);
}
