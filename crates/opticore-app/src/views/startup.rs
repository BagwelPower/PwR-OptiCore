use std::cell::RefCell;

use opticore_core::format;
use opticore_core::i18n::{self, tr, tr_fmt};
use opticore_core::startup::{Impact, StartupItem};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui::{MainWindow, StartupData, StartupRow};

#[derive(Clone)]
pub enum Message {
    Changed { name: String, enabled: bool },
    Error { name: String, error: String },
}

thread_local! {
    static LAST: RefCell<Vec<StartupItem>> = const { RefCell::new(Vec::new()) };
}

pub fn show(ui: &MainWindow, items: Vec<StartupItem>, message: Option<Message>) {
    LAST.with(|l| *l.borrow_mut() = items);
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
                }
            })
            .collect();
        (
            rows,
            items.iter().filter(|i| i.enabled).count(),
            items.len(),
        )
    });
    let d = ui.global::<StartupData>();
    d.set_items(ModelRc::new(VecModel::from(rows)));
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
