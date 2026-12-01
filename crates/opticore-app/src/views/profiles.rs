use std::cell::RefCell;
use std::collections::HashMap;

use opticore_core::APP_NAME;
use opticore_core::i18n::{tr, tr_fmt};
use opticore_core::os::OsInfo;
use opticore_core::profiles::{ProfileId, suggestions};
use opticore_core::restore::{RestoreFailure, RestorePointStatus};
use opticore_core::tweaks;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{MainWindow, ProfileTweak, Profiles};

#[derive(Default)]
struct State {
    os: Option<OsInfo>,
    profile: Option<ProfileId>,
    /// Ids shown, in order, with their selection.
    items: Vec<(&'static str, bool)>,
    /// Selection remembered per id while switching profiles.
    choices: HashMap<&'static str, bool>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Outcome of applying a profile, for the message.
pub struct ApplyResult {
    pub applied: usize,
    pub failed: Vec<(String, String)>,
    pub restore: Option<RestorePointStatus>,
}

pub fn set_os(os: Option<OsInfo>) {
    STATE.with(|s| s.borrow_mut().os = os);
}

/// Opens the page with `profile` selected.
pub fn open(ui: &MainWindow, profile: ProfileId) {
    STATE.with(|s| s.borrow_mut().profile = Some(profile));
    rebuild(ui);
    ui.global::<Profiles>().set_result("".into());
    ui.global::<crate::ui::AppState>().set_page(7);
}

pub fn select_profile(ui: &MainWindow, index: usize) {
    let p = ProfileId::ALL
        .get(index)
        .copied()
        .unwrap_or(ProfileId::Balanced);
    STATE.with(|s| s.borrow_mut().profile = Some(p));
    rebuild(ui);
}

pub fn set_selected(ui: &MainWindow, index: usize, on: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(item) = s.items.get_mut(index) {
            item.1 = on;
            let id = item.0;
            s.choices.insert(id, on);
        }
    });
    rerender(ui);
}

pub fn selected_ids() -> Vec<&'static str> {
    STATE.with(|s| {
        s.borrow()
            .items
            .iter()
            .filter(|(_, on)| *on)
            .map(|(id, _)| *id)
            .collect()
    })
}

/// Recomputes the suggested list (after a profile change or an apply).
pub fn rebuild(ui: &MainWindow) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let (Some(os), Some(profile)) = (s.os.clone(), s.profile) else {
            return;
        };
        let items: Vec<(&'static str, bool)> = suggestions(profile, &os)
            .iter()
            .map(|t| {
                let available = is_available(t.id());
                let on = available && s.choices.get(t.id()).copied().unwrap_or(true);
                (t.id(), on)
            })
            .collect();
        s.items = items;
    });
    rerender(ui);
}

fn is_available(id: &str) -> bool {
    match super::tweaks::state_of(id) {
        Some(st) => {
            st.support.is_supported()
                && !st.applied_by_us
                && st.status != Some(opticore_core::tweak::TweakStatus::Applied)
        }
        None => false,
    }
}

pub fn rerender(ui: &MainWindow) {
    let g = ui.global::<Profiles>();
    let names: Vec<SharedString> = ProfileId::ALL
        .iter()
        .map(|p| tr(p.name_key()).into())
        .collect();
    g.set_profile_names(ModelRc::new(VecModel::from(names)));
    STATE.with(|s| {
        let s = s.borrow();
        let Some(profile) = s.profile else { return };
        g.set_profile_index(profile.index() as i32);
        g.set_profile_description(tr(profile.description_key()).into());
        let rows: Vec<ProfileTweak> = s
            .items
            .iter()
            .filter_map(|(id, on)| {
                let t = tweaks::find(id)?;
                let state = super::tweaks::state_of(id);
                let available = is_available(id);
                let note = match &state {
                    Some(st) if !st.support.is_supported() => match &st.support {
                        opticore_core::tweak::Support::Unsupported { reason_key } => {
                            tr_fmt("profiles.unsupported", &[("reason", &tr(reason_key))])
                        }
                        opticore_core::tweak::Support::Supported => String::new(),
                    },
                    _ if !available => tr("profiles.already"),
                    _ => String::new(),
                };
                Some(ProfileTweak {
                    id: (*id).into(),
                    name: t.name().into(),
                    description: t.description().into(),
                    risk: t.risk() as i32,
                    risk_label: tr(t.risk().name_key()).into(),
                    selected: *on,
                    available,
                    note: note.into(),
                })
            })
            .collect();
        g.set_any_selected(s.items.iter().any(|(_, on)| *on));
        g.set_items(ModelRc::new(VecModel::from(rows)));
    });
}

pub fn progress(ui: &MainWindow, index: usize, total: usize, id: &str) {
    let name = tweaks::find(id)
        .map(|t| t.name())
        .unwrap_or_else(|| id.to_owned());
    ui.global::<Profiles>().set_progress(
        tr_fmt(
            "profiles.progress",
            &[
                ("index", &(index + 1).to_string()),
                ("total", &total.to_string()),
                ("name", &name),
            ],
        )
        .into(),
    );
}

pub fn finished(ui: &MainWindow, r: ApplyResult) {
    let mut parts = vec![tr_fmt(
        "profiles.result",
        &[("applied", &r.applied.to_string())],
    )];
    if !r.failed.is_empty() {
        let list = r
            .failed
            .iter()
            .map(|(id, e)| {
                let name = tweaks::find(id)
                    .map(|t| t.name())
                    .unwrap_or_else(|| id.clone());
                format!("{name} ({e})")
            })
            .collect::<Vec<_>>()
            .join("; ");
        parts.push(tr_fmt("profiles.result_failed", &[("list", &list)]));
    }
    match r.restore {
        Some(RestorePointStatus::Created { .. }) => parts.push(tr("restore.created")),
        Some(RestorePointStatus::ProbablySkipped {
            frequency_minutes, ..
        }) => parts.push(tr_fmt(
            "restore.skipped",
            &[("minutes", &frequency_minutes.to_string())],
        )),
        Some(RestorePointStatus::Failed(RestoreFailure::Disabled)) => {
            parts.push(tr("restore.disabled"))
        }
        Some(RestorePointStatus::Failed(e)) => {
            parts.push(tr_fmt("restore.failed", &[("error", &e.to_string())]))
        }
        None => {}
    }
    if r.applied > 0 {
        parts.push(tr_fmt("profiles.restart_hint", &[("app", APP_NAME)]));
    }
    let g = ui.global::<Profiles>();
    g.set_progress("".into());
    g.set_result(parts.join("\n").into());
    g.set_busy(false);
    rebuild(ui);
}
