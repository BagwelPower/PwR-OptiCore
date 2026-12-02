use std::cell::RefCell;

use opticore_core::i18n::{tr, tr_fmt};
use opticore_core::sys::battery::PowerSource;
use opticore_core::tweak::{Category, Support, TweakStatus};
use opticore_core::tweaks;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui::{MainWindow, TweakRow, Tweaks};

/// State of one tweak as measured by the worker.
#[derive(Debug, Clone)]
pub struct TweakState {
    pub id: &'static str,
    pub support: Support,
    pub status: Option<TweakStatus>,
    /// An applied journal entry exists (we made the current state).
    pub applied_by_us: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    Applied(&'static str),
    Reverted(&'static str),
    ApplyFailed(&'static str, String),
    RevertFailed(&'static str, String),
}

#[derive(Default)]
struct Last {
    states: Vec<TweakState>,
    power: Option<PowerSource>,
}

thread_local! {
    static LAST: RefCell<Last> = RefCell::new(Last::default());
}

pub fn show(
    ui: &MainWindow,
    states: Vec<TweakState>,
    power: Option<PowerSource>,
    message: Option<Message>,
) {
    LAST.with(|l| *l.borrow_mut() = Last { states, power });
    rerender(ui);
    if let Some(m) = message {
        let name = |id: &str| {
            tweaks::find(id)
                .map(|t| t.name())
                .unwrap_or_else(|| id.to_owned())
        };
        let id = match &m {
            Message::Applied(id)
            | Message::Reverted(id)
            | Message::ApplyFailed(id, _)
            | Message::RevertFailed(id, _) => *id,
        };
        let page = match tweaks::find(id).map(|t| t.category()) {
            Some(Category::Privacy) => 1,
            Some(Category::Cleanup) => 2,
            _ => 0,
        };
        let text = match m {
            Message::Applied(id) => tr_fmt("tweak.applied_msg", &[("name", &name(id))]),
            Message::Reverted(id) => tr_fmt("tweak.reverted_msg", &[("name", &name(id))]),
            Message::ApplyFailed(id, e) => {
                tr_fmt("tweak.failed_msg", &[("name", &name(id)), ("error", &e)])
            }
            Message::RevertFailed(id, e) => tr_fmt(
                "tweak.revert_failed_msg",
                &[("name", &name(id)), ("error", &e)],
            ),
        };
        let g = ui.global::<Tweaks>();
        g.set_message_page(page);
        g.set_message(text.into());
    }
}

/// Last known state of a tweak (for the Profiles page).
pub fn state_of(id: &str) -> Option<TweakState> {
    LAST.with(|l| l.borrow().states.iter().find(|s| s.id == id).cloned())
}

fn row(state: &TweakState, power: Option<PowerSource>) -> Option<TweakRow> {
    let t = tweaks::find(state.id)?;
    let supported = state.support.is_supported();
    let on = state.applied_by_us || state.status == Some(TweakStatus::Applied);
    let status_label = match (&state.support, state.status) {
        (Support::Unsupported { reason_key }, _) => {
            tr_fmt("status.unsupported", &[("reason", &tr(reason_key))])
        }
        _ if state.applied_by_us => tr("status.applied"),
        (_, Some(TweakStatus::Applied)) => tr("status.by_windows"),
        (_, Some(TweakStatus::Partial)) => tr("status.partial"),
        (_, Some(TweakStatus::NotApplied)) => tr("status.not_applied"),
        _ => tr("status.unknown"),
    };
    let warning = match (t.category(), power) {
        (Category::Power, Some(p)) if p.on_battery() => tr("tweak.battery_warning"),
        (Category::Power, Some(p)) if p.has_battery => tr("tweak.laptop_note"),
        _ => String::new(),
    };
    Some(TweakRow {
        id: state.id.into(),
        name: t.name().into(),
        description: t.description().into(),
        risk: t.risk() as i32,
        risk_label: tr(t.risk().name_key()).into(),
        status_label: status_label.into(),
        on,
        // Something Windows already has (not made by us) cannot be "undone".
        can_toggle: supported && (!on || state.applied_by_us),
        supported,
        details: t.technical_details().join("\n").into(),
        warning: warning.into(),
    })
}

pub fn rerender(ui: &MainWindow) {
    let (perf, privacy, cleanup) = LAST.with(|l| {
        let l = l.borrow();
        let mut perf = Vec::new();
        let mut privacy = Vec::new();
        let mut cleanup = Vec::new();
        for s in &l.states {
            let Some(r) = row(s, l.power) else { continue };
            match tweaks::find(s.id).map(|t| t.category()) {
                Some(Category::Privacy) => privacy.push(r),
                Some(Category::Cleanup) => cleanup.push(r),
                _ => perf.push(r),
            }
        }
        (perf, privacy, cleanup)
    });
    let g = ui.global::<Tweaks>();
    g.set_performance(ModelRc::new(VecModel::from(perf)));
    g.set_privacy(ModelRc::new(VecModel::from(privacy)));
    g.set_cleanup(ModelRc::new(VecModel::from(cleanup)));
    g.set_busy(false);
    super::profiles::rebuild(ui);
}
