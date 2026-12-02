//! Turns a `SystemReport` into the strings shown on the Overview page.

use std::cell::RefCell;

use opticore_core::format;
use opticore_core::health::{Action, Finding, Severity};
use opticore_core::i18n::{self, tr, tr_fmt};
use opticore_core::metrics::{BootTimeUnavailable, DiskType, SystemReport};
use opticore_core::report::{Comparison, Delta, ReportState};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{CompareRow, HealthRow, InfoRow, MainWindow, Overview};

/// Last analysis: report, before/after comparison and health findings.
type Last = (SystemReport, Option<Comparison>, Vec<Finding>);

thread_local! {
    /// Executable names of enabled startup items (to mark them in the list).
    static STARTUP_EXES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Last report, kept on the UI thread so a language change can re-render it.
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

fn row(label_key: &str, value: String, hint: String) -> InfoRow {
    InfoRow {
        label: tr(label_key).into(),
        value: value.into(),
        hint: hint.into(),
    }
}

pub fn show(
    ui: &MainWindow,
    report: SystemReport,
    comparison: Option<Comparison>,
    findings: Vec<Finding>,
) {
    LAST.with(|l| *l.borrow_mut() = Some((report, comparison, findings)));
    rerender(ui);
}

/// Remembers which executables start with Windows.
pub fn set_startup_exes(exes: Vec<String>) {
    STARTUP_EXES.with(|e| *e.borrow_mut() = exes);
}

/// The recommended profile of the last analysis.
pub fn recommended() -> Option<opticore_core::profiles::ProfileId> {
    LAST.with(|l| {
        l.borrow()
            .as_ref()
            .map(|(r, _, _)| r.recommendation.profile)
    })
}

/// Re-applies the last report (e.g. after the language changed).
pub fn rerender(ui: &MainWindow) {
    LAST.with(|l| {
        if let Some((r, c, f)) = l.borrow().as_ref() {
            render(ui, r);
            render_comparison(ui, c.as_ref());
            render_health(ui, f);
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
    let usage_hint = tr_fmt(
        "overview.usage_hint_self",
        &[("self", &format::bytes(lang, snap.self_memory))],
    );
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
            usage_hint,
        ),
        row(
            "overview.cpu_used",
            format::percent(lang, snap.cpu_percent),
            tr("overview.usage_hint"),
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
    o.set_recommended_index(rec.profile.index() as i32);

    // Boot trend, oldest first; the newest bar is highlighted.
    let boots: Vec<u64> = r.boot_history.iter().rev().map(|b| b.total_ms).collect();
    let max = boots.iter().copied().max().unwrap_or(0).max(1) as f32;
    let bars: Vec<f32> = boots.iter().map(|&b| b as f32 / max).collect();
    let labels: Vec<SharedString> = boots
        .iter()
        .map(|&b| format::seconds_from_ms(lang, b).into())
        .collect();
    let summary = if boots.len() > 1 {
        let avg = boots.iter().sum::<u64>() / boots.len() as u64;
        tr_fmt(
            "overview.boot_trend",
            &[
                ("count", &boots.len().to_string()),
                ("avg", &format::seconds_from_ms(lang, avg)),
                (
                    "min",
                    &format::seconds_from_ms(lang, boots.iter().copied().min().unwrap_or(0)),
                ),
                ("max", &format::seconds_from_ms(lang, max as u64)),
            ],
        )
    } else {
        String::new()
    };
    let top: Vec<InfoRow> = r
        .top_processes
        .iter()
        .map(|g| {
            let starts =
                STARTUP_EXES.with(|e| e.borrow().iter().any(|x| x.eq_ignore_ascii_case(&g.name)));
            let mut hint = if g.count > 1 {
                tr_fmt("overview.process_count", &[("count", &g.count.to_string())])
            } else {
                String::new()
            };
            if starts {
                if !hint.is_empty() {
                    hint.push_str(" · ");
                }
                hint.push_str(&tr("overview.process_starts_with_windows"));
            }
            InfoRow {
                label: g.name.clone().into(),
                value: format::bytes(lang, g.memory).into(),
                hint: hint.into(),
            }
        })
        .collect();
    o.set_top_processes(ModelRc::new(VecModel::from(top)));
    let (advice, startup_hint) = memory_advice(r, ram_percent);
    o.set_memory_advice(ModelRc::new(VecModel::from(
        advice
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    )));
    o.set_memory_advice_startup(startup_hint);
    o.set_boot_bars(ModelRc::new(VecModel::from(bars)));
    o.set_boot_labels(ModelRc::new(VecModel::from(labels)));
    o.set_boot_summary(summary.into());
    o.set_has_data(true);
    o.set_loading(false);
}

/// Concrete, actionable notes about memory use. The second value asks for
/// a button to the Startup page.
fn memory_advice(r: &SystemReport, ram_percent: f32) -> (Vec<String>, bool) {
    let lang = i18n::language();
    let mut out = Vec::new();
    let starts =
        |name: &str| STARTUP_EXES.with(|e| e.borrow().iter().any(|x| x.eq_ignore_ascii_case(name)));
    let from_startup: Vec<_> = r.top_processes.iter().filter(|g| starts(&g.name)).collect();
    if ram_percent >= 85.0 {
        out.push(tr_fmt(
            "memory.high",
            &[("percent", &format::percent(lang, ram_percent))],
        ));
    }
    if !from_startup.is_empty() {
        let total: u64 = from_startup.iter().map(|g| g.memory).sum();
        let names = from_startup
            .iter()
            .map(|g| g.name.trim_end_matches(".exe"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(tr_fmt(
            "memory.startup",
            &[("total", &format::bytes(lang, total)), ("names", &names)],
        ));
    }
    if r.top_processes
        .iter()
        .any(|g| g.name.eq_ignore_ascii_case("msedge.exe"))
    {
        out.push(tr("memory.edge"));
    }
    if r.hardware.ram_total > 0
        && r.hardware.ram_total <= 4 * 1024 * 1024 * 1024 + 256 * 1024 * 1024
    {
        out.push(tr("memory.low_ram"));
    }
    (out, !from_startup.is_empty())
}

fn delta_row(label_key: &str, d: &Delta, fmt: impl Fn(f64) -> String) -> CompareRow {
    let pct = d.percent();
    let (change, verdict) = match pct {
        Some(p) if p.abs() < 2.0 => (tr("report.same"), 0),
        Some(p) => {
            let sign = if p < 0.0 { "-" } else { "+" };
            let text = match i18n::language() {
                i18n::Language::Tr => format!("{sign}%{:.0}", p.abs()),
                i18n::Language::En => format!("{sign}{:.0}%", p.abs()),
            };
            (text, if p < 0.0 { 1 } else { -1 })
        }
        None => (String::new(), 0),
    };
    CompareRow {
        label: tr(label_key).into(),
        before: fmt(d.before).into(),
        after: fmt(d.after).into(),
        change: change.into(),
        verdict,
    }
}

fn render_comparison(ui: &MainWindow, c: Option<&Comparison>) {
    let lang = i18n::language();
    let o = ui.global::<Overview>();
    let Some(c) = c else {
        o.set_has_baseline(false);
        o.set_compare_state(tr("report.none").into());
        o.set_compare_rows(ModelRc::new(VecModel::from(Vec::<CompareRow>::new())));
        return;
    };
    o.set_has_baseline(true);
    let state = match c.state {
        ReportState::NeedsRestart => tr("report.needs_restart"),
        ReportState::WaitingForBootEvent => tr("report.waiting_boot"),
        ReportState::Ready => tr("report.ready"),
    };
    o.set_compare_state(state.into());
    let mut rows = Vec::new();
    if c.state != ReportState::NeedsRestart {
        if let Some(b) = &c.boot_ms {
            rows.push(delta_row("report.boot", b, |v| {
                format::seconds_from_ms(lang, v as u64)
            }));
        }
        rows.push(delta_row("report.ram", &c.ram_used, |v| {
            format::bytes(lang, v as u64)
        }));
        if let Some(d) = &c.startup_items {
            rows.push(delta_row("report.startup", d, |v| format!("{v:.0}")));
        }
        if let Some(d) = &c.running_services {
            rows.push(delta_row("report.services", d, |v| format!("{v:.0}")));
        }
    }
    o.set_compare_rows(ModelRc::new(VecModel::from(rows)));
}

fn render_health(ui: &MainWindow, findings: &[Finding]) {
    let lang = i18n::language();
    let rows: Vec<HealthRow> = findings
        .iter()
        .map(|f| {
            let text = match f {
                Finding::DiskUnhealthy { name } => {
                    tr_fmt("health.disk_unhealthy", &[("name", name)])
                }
                Finding::DiskWarning { name } => tr_fmt("health.disk_warning", &[("name", name)]),
                Finding::DisksHealthy { count } => {
                    tr_fmt("health.disks_ok", &[("count", &count.to_string())])
                }
                Finding::LowSpace { free, total, .. } => tr_fmt(
                    "health.low_space",
                    &[
                        ("free", &format::bytes(lang, *free)),
                        ("total", &format::bytes(lang, *total)),
                    ],
                ),
                Finding::SpaceOk { free } => {
                    tr_fmt("health.space_ok", &[("free", &format::bytes(lang, *free))])
                }
                Finding::Hdd => tr("health.hdd"),
                Finding::LongUptime { days } => {
                    tr_fmt("health.uptime", &[("days", &days.to_string())])
                }
                Finding::PowerSaver => tr("health.power_saver"),
                Finding::ManyStartup { count } => {
                    tr_fmt("health.many_startup", &[("count", &count.to_string())])
                }
                Finding::SlowBoot { ms } => tr_fmt(
                    "health.slow_boot",
                    &[("time", &format::seconds_from_ms(lang, *ms))],
                ),
                Finding::Windows10EndOfSupport => tr("health.win10_eos"),
            };
            let (page, label) = match f.action() {
                Action::None => (-1, String::new()),
                Action::Startup => (1, tr("health.action_startup")),
                Action::Performance => (2, tr("health.action_performance")),
                Action::Cleanup => (3, tr("health.action_cleanup")),
            };
            HealthRow {
                text: text.into(),
                severity: match f.severity() {
                    Severity::Problem => 3,
                    Severity::Warning => 2,
                    Severity::Info => 1,
                    Severity::Good => 0,
                },
                page,
                action: label.into(),
            }
        })
        .collect();
    ui.global::<Overview>()
        .set_health(ModelRc::new(VecModel::from(rows)));
}
