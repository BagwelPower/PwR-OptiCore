//! Turns a `SystemReport` into the strings shown on the Overview page.

use std::cell::RefCell;

use opticore_core::format;
use opticore_core::i18n::{self, tr, tr_fmt};
use opticore_core::metrics::{BootTimeUnavailable, DiskType, SystemReport};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{InfoRow, MainWindow, Overview};

thread_local! {
    /// Last report, kept on the UI thread so a language change can re-render it.
    static LAST: RefCell<Option<SystemReport>> = const { RefCell::new(None) };
}

fn row(label_key: &str, value: String, hint: String) -> InfoRow {
    InfoRow {
        label: tr(label_key).into(),
        value: value.into(),
        hint: hint.into(),
    }
}

pub fn show(ui: &MainWindow, report: SystemReport) {
    LAST.with(|l| *l.borrow_mut() = Some(report));
    rerender(ui);
}

/// Re-applies the last report (e.g. after the language changed).
pub fn rerender(ui: &MainWindow) {
    LAST.with(|l| {
        if let Some(r) = l.borrow().as_ref() {
            render(ui, r);
        }
    });
}

fn render(ui: &MainWindow, r: &SystemReport) {
    let lang = i18n::language();
    let hw = &r.hardware;
    let snap = &r.snapshot;
    let unknown = || tr("overview.unknown");

    let cpu_hint = match hw.physical_cores {
        Some(p) => tr_fmt(
            "overview.cores",
            &[
                ("physical", &p.to_string()),
                ("logical", &hw.logical_cores.to_string()),
            ],
        ),
        None => tr_fmt(
            "overview.threads",
            &[("logical", &hw.logical_cores.to_string())],
        ),
    };
    let disk = hw.system_disk.as_ref().map_or_else(unknown, |d| {
        let kind = match d.kind {
            DiskType::Ssd => tr("overview.ssd"),
            DiskType::Hdd => tr("overview.hdd"),
            DiskType::Unknown => tr("overview.disk_unknown"),
        };
        tr_fmt(
            "overview.disk_value",
            &[
                ("kind", &kind),
                ("total", &format::bytes(lang, d.total)),
                ("free", &format::bytes(lang, d.available)),
            ],
        )
    });
    let gpu = if hw.gpus.is_empty() {
        tr("overview.none")
    } else {
        hw.gpus
            .iter()
            .map(|g| match g.memory {
                Some(m) if m > 0 => format!("{} ({})", g.name, format::bytes(lang, m)),
                _ => g.name.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let device = match hw.power {
        Some(p) if p.has_battery => {
            let percent = p
                .battery_percent
                .map_or_else(|| "?".into(), |b| format::percent(lang, f32::from(b)));
            let mut s = tr_fmt("overview.laptop", &[("percent", &percent)]);
            match p.on_ac {
                Some(true) => s = format!("{s}, {}", tr("overview.laptop_ac")),
                Some(false) => s = format!("{s}, {}", tr("overview.laptop_battery")),
                None => {}
            }
            s
        }
        Some(_) => tr("overview.desktop"),
        None => tr("overview.device_unknown"),
    };

    let system_rows = vec![
        row(
            "overview.windows",
            r.os.as_ref().map_or_else(unknown, |o| o.display_name()),
            String::new(),
        ),
        row(
            "overview.cpu",
            if hw.cpu_name.is_empty() {
                unknown()
            } else {
                hw.cpu_name.clone()
            },
            cpu_hint,
        ),
        row(
            "overview.ram",
            format::bytes(lang, hw.ram_total),
            String::new(),
        ),
        row("overview.disk", disk, String::new()),
        row("overview.gpu", gpu, String::new()),
        row("overview.device", device, String::new()),
    ];

    let ram_percent = if snap.ram_total > 0 {
        snap.ram_used as f32 * 100.0 / snap.ram_total as f32
    } else {
        0.0
    };
    let opt = |v: Option<usize>| v.map_or_else(|| tr("overview.not_yet"), |n| n.to_string());
    let (boot_value, boot_hint) = match &snap.boot {
        Ok(b) => (
            format::seconds_from_ms(lang, b.total_ms),
            tr_fmt(
                "overview.boot_hint",
                &[
                    (
                        "main",
                        &b.main_path_ms
                            .map_or_else(|| "?".into(), |m| format::seconds_from_ms(lang, m)),
                    ),
                    (
                        "post",
                        &b.post_boot_ms
                            .map_or_else(|| "?".into(), |m| format::seconds_from_ms(lang, m)),
                    ),
                ],
            ),
        ),
        Err(BootTimeUnavailable::NoEvent) => ("—".into(), tr("overview.boot_no_event")),
        Err(BootTimeUnavailable::ChannelError(e)) => {
            ("—".into(), tr_fmt("overview.boot_error", &[("error", e)]))
        }
        Err(BootTimeUnavailable::Unparsable) => ("—".into(), tr("overview.boot_unparsable")),
    };
    let usage_hint = tr("overview.usage_hint");
    let usage_rows = vec![
        row(
            "overview.ram_used",
            tr_fmt(
                "overview.ram_used_value",
                &[
                    ("used", &format::bytes(lang, snap.ram_used)),
                    ("total", &format::bytes(lang, snap.ram_total)),
                    ("percent", &format::percent(lang, ram_percent)),
                ],
            ),
            usage_hint.clone(),
        ),
        row(
            "overview.cpu_used",
            format::percent(lang, snap.cpu_percent),
            usage_hint,
        ),
        row(
            "overview.processes",
            snap.process_count.to_string(),
            String::new(),
        ),
        row(
            "overview.services",
            opt(snap.running_services),
            String::new(),
        ),
        row("overview.startup", opt(snap.startup_items), String::new()),
        row("overview.boot", boot_value, boot_hint),
    ];

    let rec = &r.recommendation;
    let reasons: Vec<SharedString> = rec.reasons.iter().map(|k| tr(k).into()).collect();

    let o = ui.global::<Overview>();
    o.set_system_rows(ModelRc::new(VecModel::from(system_rows)));
    o.set_usage_rows(ModelRc::new(VecModel::from(usage_rows)));
    o.set_profile_name(tr(rec.profile.name_key()).into());
    o.set_profile_reasons(ModelRc::new(VecModel::from(reasons)));
    o.set_has_data(true);
    o.set_loading(false);
}
