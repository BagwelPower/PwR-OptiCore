use std::cell::RefCell;

use opticore_core::autostart::{self, Kind};
use opticore_core::format;
use opticore_core::i18n::{self, tr, tr_fmt};
use opticore_core::startup::{Impact, StartupItem};
use opticore_core::sys::tasks::TriggerKind;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui::{MainWindow, StartupData, StartupRow};

#[derive(Clone)]
pub enum Message {
    Changed { name: String, enabled: bool },
    Error { name: String, error: String },
}

thread_local! {
    static LAST: RefCell<Vec<StartupItem>> = const { RefCell::new(Vec::new()) };
    static EXTRA: RefCell<Vec<autostart::Item>> = const { RefCell::new(Vec::new()) };
}

pub fn show(
    ui: &MainWindow,
    items: Vec<StartupItem>,
    extra: Vec<autostart::Item>,
    message: Option<Message>,
) {
    LAST.with(|l| *l.borrow_mut() = items);
    EXTRA.with(|l| *l.borrow_mut() = extra);
    rerender(ui);
    if let Some(m) = message {
        let text = match m {
            Message::Changed {
                name,
                enabled: true,
            } => tr_fmt("startup.changed_on", &[("name", &name)]),
            Message::Changed {
                name,
                enabled: false,
            } => tr_fmt("startup.changed_off", &[("name", &name)]),
            Message::Error { name, error } => {
                tr_fmt("startup.error", &[("name", &name), ("error", &error)])
            }
        };
        ui.global::<StartupData>().set_message(text.into());
    }
}

pub fn rerender(ui: &MainWindow) {
    let lang = i18n::language();
    let (rows, enabled, total) = LAST.with(|l| {
        let items = l.borrow();
        // Biggest recorded slow-down first, then enabled items, then by name.
        let mut sorted: Vec<&StartupItem> = items.iter().collect();
        sorted.sort_by_key(|i| {
            let slow = match i.impact {
                Impact::Measured { degradation_ms, .. } => degradation_ms,
                Impact::NotMeasured => 0,
            };
            (std::cmp::Reverse(slow), !i.enabled, i.name.to_lowercase())
        });
        let rows: Vec<StartupRow> = sorted
            .into_iter()
            .map(|i| {
                let (impact, measured) = match &i.impact {
                    Impact::Measured {
                        total_ms,
                        degradation_ms,
                    } => (
                        tr_fmt(
                            "startup.impact_measured",
                            &[
                                (
                                    "degradation",
                                    &format::seconds_from_ms(lang, *degradation_ms),
                                ),
                                ("total", &format::seconds_from_ms(lang, *total_ms)),
                            ],
                        ),
                        true,
                    ),
                    Impact::NotMeasured => (tr("startup.impact_none"), false),
                };
                StartupRow {
                    id: i.id.clone().into(),
                    name: i.name.clone().into(),
                    publisher: i
                        .publisher
                        .clone()
                        .unwrap_or_else(|| tr("startup.publisher_unknown"))
                        .into(),
                    command: i.command.clone().into(),
                    source: tr(i.source.name_key()).into(),
                    impact: impact.into(),
                    impact_measured: measured,
                    enabled: i.enabled,
                    protected: i.protected,
                    note: if i.protected {
                        tr("startup.protected_note").into()
                    } else {
                        Default::default()
                    },
                    note_strong: true,
                }
            })
            .collect();
        (
            rows,
            items.iter().filter(|i| i.enabled).count(),
            items.len(),
        )
    });
    let extra_rows: Vec<StartupRow> = EXTRA.with(|l| l.borrow().iter().map(extra_row).collect());
    let d = ui.global::<StartupData>();
    d.set_items(ModelRc::new(VecModel::from(rows)));
    d.set_extra_items(ModelRc::new(VecModel::from(extra_rows)));
    d.set_summary(
        tr_fmt(
            "startup.summary",
            &[
                ("enabled", &enabled.to_string()),
                ("total", &total.to_string()),
            ],
        )
        .into(),
    );
    d.set_loading(false);
}

fn extra_row(i: &autostart::Item) -> StartupRow {
    let when: Vec<String> = i
        .triggers
        .iter()
        .map(|t| {
            tr(match t {
                TriggerKind::Boot => "autostart.when_boot",
                TriggerKind::Logon => "autostart.when_logon",
                TriggerKind::Schedule => "autostart.when_schedule",
                TriggerKind::Idle => "autostart.when_idle",
                TriggerKind::Event => "autostart.when_event",
                TriggerKind::Other => "autostart.when_other",
            })
        })
        .collect();
    let source = match i.kind {
        Kind::Task if when.is_empty() => tr("autostart.kind_task"),
        Kind::Task => tr_fmt("autostart.kind_task_when", &[("when", &when.join(", "))]),
        Kind::Service if i.running => tr("autostart.kind_service_running"),
        Kind::Service => tr("autostart.kind_service"),
    };
    let (note, strong) = match (i.protected, i.updater) {
        (Some(p), _) => (tr(p.reason_key()), true),
        (None, true) => (tr("autostart.updater_note"), false),
        (None, false) if i.kind == Kind::Service => (tr("autostart.service_note"), false),
        _ => (String::new(), false),
    };
    StartupRow {
        id: i.id.clone().into(),
        name: i.name.clone().into(),
        publisher: i
            .publisher
            .clone()
            .unwrap_or_else(|| tr("startup.publisher_unknown"))
            .into(),
        command: i
            .program
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
            .into(),
        source: source.into(),
        impact: String::new().into(),
        impact_measured: false,
        enabled: i.enabled,
        protected: i.protected.is_some(),
        note: note.into(),
        note_strong: strong,
    }
}
