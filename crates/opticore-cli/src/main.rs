//! `pwr-opticore-cli` — the command-line interface.
//!
//! Same core, same journal and the same safety rules as the desktop app:
//! every change is journaled first and can be undone (also from the app),
//! medium/high risk changes need confirmation (or `--yes`), and only one
//! instance (app or CLI) may change the system at a time.

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::SystemTime;

use anyhow::anyhow;
use opticore_core::batch::{BatchEvent, BatchOptions, apply_batch, apply_one};
use opticore_core::cleanup::{self, CleanupResult, CleanupRoots, CleanupTarget};
use opticore_core::i18n::{self, tr, tr_fmt};
use opticore_core::instance::{InstanceLock, LockError};
use opticore_core::journal::Journal;
use opticore_core::paths::AppPaths;
use opticore_core::profile_file::ProfileFile;
use opticore_core::profiles::{ProfileId, suggestions};
use opticore_core::startup::{self, StartupFolders};
use opticore_core::sys::session;
use opticore_core::tweak::{Support, Tweak, TweakStatus};
use opticore_core::{APP_NAME, APP_VERSION, format, metrics, tweaks};
use serde_json::json;

/// Process exit codes (documented in `help`).
mod code {
    pub const USAGE: u8 = 2;
    pub const NOT_ELEVATED: u8 = 3;
    pub const ALREADY_RUNNING: u8 = 4;
}

struct Opts {
    args: Vec<String>,
    yes: bool,
    json: bool,
    restore_point: bool,
}

impl Opts {
    fn parse() -> Self {
        let mut args = Vec::new();
        let (mut yes, mut json, mut restore_point) = (false, false, false);
        for a in std::env::args().skip(1) {
            match a.as_str() {
                "--yes" | "-y" => yes = true,
                "--json" => json = true,
                "--restore-point" => restore_point = true,
                _ => args.push(a),
            }
        }
        Self {
            args,
            yes,
            json,
            restore_point,
        }
    }
    fn arg(&self, i: usize) -> Option<&str> {
        self.args.get(i).map(String::as_str)
    }
}

/// What a command needs before it runs.
struct Ctx {
    paths: AppPaths,
    env: opticore_core::environment::Startup,
    _lock: Option<InstanceLock>,
}

enum Failure {
    Usage(String),
    NotElevated,
    AlreadyRunning,
    Other(anyhow::Error),
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Self {
        Failure::Other(e)
    }
}

fn main() -> ExitCode {
    let opts = Opts::parse();
    // Same language as the app: the saved preference, else Windows' language.
    let pref = AppPaths::resolve()
        .ok()
        .and_then(|p| opticore_core::settings::Settings::load(&p.settings_file()).ok())
        .unwrap_or_default()
        .language;
    i18n::set_language(pref.resolve());
    match run(&opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(msg)) => {
            eprintln!("{msg}\n");
            eprintln!("{}", help());
            ExitCode::from(code::USAGE)
        }
        Err(Failure::NotElevated) => {
            eprintln!("{}", tr("cli.not_elevated"));
            ExitCode::from(code::NOT_ELEVATED)
        }
        Err(Failure::AlreadyRunning) => {
            eprintln!("{}", tr_fmt("cli.already_running", &[("app", APP_NAME)]));
            ExitCode::from(code::ALREADY_RUNNING)
        }
        Err(Failure::Other(e)) => {
            tracing::error!(error = format!("{e:#}"), "command failed");
            eprintln!("{}", tr_fmt("cli.error", &[("error", &format!("{e:#}"))]));
            ExitCode::FAILURE
        }
    }
}

fn help() -> String {
    tr_fmt("cli.help", &[("app", APP_NAME), ("version", APP_VERSION)])
}

/// Read-only commands work without elevation; the others need it.
fn changes_system(opts: &Opts) -> bool {
    matches!(
        (opts.arg(0), opts.arg(1)),
        (Some("apply" | "revert" | "profile" | "maintenance"), _)
            | (Some("startup"), Some("enable" | "disable"))
            | (Some("cleanup"), Some("run"))
    )
}

fn open(opts: &Opts) -> Result<Ctx, Failure> {
    let paths = AppPaths::resolve().map_err(|e| Failure::Other(e.into()))?;
    let write = changes_system(opts);
    if write && !session::is_elevated() {
        return Err(Failure::NotElevated);
    }
    let elevated = session::is_elevated();
    if elevated {
        paths
            .prepare()
            .map_err(|e| Failure::Other(anyhow!(e).context("cannot prepare the data directory")))?;
    }
    init_logging(elevated.then(|| paths.logs_dir()).as_deref());
    tracing::info!(version = APP_VERSION, args = ?opts.args, "cli start");

    let lock = if write {
        match InstanceLock::acquire(&paths.lock_file()) {
            Ok(l) => Some(l),
            Err(LockError::AlreadyRunning) => return Err(Failure::AlreadyRunning),
            Err(e) => return Err(Failure::Other(e.into())),
        }
    } else {
        None
    };
    let env = opticore_core::environment::startup_with(&paths, write)
        .map_err(|e| Failure::Other(anyhow!(e).context("cannot open the change journal")))?;
    if let Some(u) = &env.other_user {
        eprintln!(
            "{}",
            tr_fmt(
                "session.mismatch",
                &[
                    ("app", APP_NAME),
                    ("process", &u.process_user),
                    ("session", &u.session_user)
                ]
            )
        );
    }
    Ok(Ctx {
        paths,
        env,
        _lock: lock,
    })
}

fn init_logging(dir: Option<&std::path::Path>) {
    use tracing_subscriber::filter::LevelFilter;
    let file = dir.and_then(|d| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(d.join("opticore-cli.log"))
            .ok()
    });
    let builder = tracing_subscriber::fmt().with_ansi(false);
    let _ = match file {
        Some(f) => builder
            .with_max_level(LevelFilter::INFO)
            .with_writer(std::sync::Mutex::new(f))
            .try_init(),
        None => builder
            .with_max_level(LevelFilter::WARN)
            .with_writer(std::io::stderr)
            .try_init(),
    };
}

fn run(opts: &Opts) -> Result<(), Failure> {
    let Some(cmd) = opts.arg(0) else {
        println!("{}", help());
        return Ok(());
    };
    if matches!(cmd, "help" | "--help" | "-h" | "/?") {
        println!("{}", help());
        return Ok(());
    }
    if matches!(cmd, "--version" | "version") {
        println!("{APP_NAME} {APP_VERSION}");
        return Ok(());
    }
    let known = [
        "analyze",
        "list",
        "apply",
        "revert",
        "profile",
        "startup",
        "cleanup",
        "journal",
        "maintenance",
    ];
    if !known.contains(&cmd) {
        return Err(Failure::Usage(tr_fmt(
            "cli.unknown_command",
            &[("cmd", cmd)],
        )));
    }
    let ctx = open(opts)?;
    match cmd {
        "analyze" => analyze(&ctx, opts),
        "list" => list(&ctx, opts),
        "apply" => apply(&ctx, opts),
        "revert" => revert(&ctx, opts),
        "profile" => profile(&ctx, opts),
        "startup" => startup_cmd(&ctx, opts),
        "cleanup" => cleanup_cmd(&ctx, opts),
        "journal" => journal_cmd(&ctx, opts),
        "maintenance" => maintenance(&ctx),
        _ => Err(Failure::Usage(tr_fmt(
            "cli.unknown_command",
            &[("cmd", cmd)],
        ))),
    }
}

// ---- helpers ------------------------------------------------------------

fn journal(ctx: &Ctx) -> anyhow::Result<Journal> {
    // Without elevation, never create the data directory (it must be created
    // and secured by an elevated run); read from an empty temporary one.
    let dir = ctx.paths.journal_dir();
    let dir = if !session::is_elevated() && !dir.is_dir() {
        std::env::temp_dir().join(format!("opticore-empty-journal-{}", std::process::id()))
    } else {
        dir
    };
    Ok(Journal::open(dir, ctx.env.system.clone())?)
}

fn os(ctx: &Ctx) -> anyhow::Result<opticore_core::os::OsInfo> {
    ctx.env.os.clone().ok_or_else(|| anyhow!(tr("cli.no_os")))
}

fn support_of(ctx: &Ctx, t: &dyn Tweak, os: &opticore_core::os::OsInfo) -> Support {
    if ctx.env.other_user.is_some() && t.applies_to_process_user() {
        Support::Unsupported {
            reason_key: "support.other_user",
        }
    } else {
        t.support(os)
    }
}

fn find_tweak(id: &str) -> Result<&'static dyn Tweak, Failure> {
    tweaks::find(id).ok_or_else(|| Failure::Usage(tr_fmt("cli.unknown_tweak", &[("id", id)])))
}

/// Asks "y/N" unless `--yes` was given.
fn confirm(opts: &Opts, question: &str) -> bool {
    if opts.yes {
        return true;
    }
    print!("{question} [{}] ", tr("cli.yes_no"));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    let a = line.trim().to_lowercase();
    a == "y" || a == "yes" || a == "e" || a == "evet"
}

fn status_text(s: Option<TweakStatus>, ours: bool) -> String {
    if ours {
        return tr("status.applied");
    }
    match s {
        Some(TweakStatus::Applied) => tr("status.by_windows"),
        Some(TweakStatus::NotApplied) => tr("status.not_applied"),
        Some(TweakStatus::Partial) => tr("status.partial"),
        _ => tr("status.unknown"),
    }
}

// ---- commands -----------------------------------------------------------

fn analyze(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let slow = startup::slow_start_records(200);
    let items = startup::scan(&ctx.env.system, &StartupFolders::detect(), &slow);
    let enabled = items.iter().filter(|i| i.enabled).count();
    let r = metrics::collect(&ctx.env.system, ctx.env.os.clone(), Some(enabled));
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&r).map_err(|e| Failure::Other(e.into()))?
        );
        return Ok(());
    }
    let lang = i18n::language();
    let line = |k: &str, v: String| println!("{:<24} {v}", tr(k));
    line(
        "overview.windows",
        r.os.as_ref()
            .map_or_else(|| tr("overview.unknown"), |o| o.display_name()),
    );
    line(
        "overview.cpu",
        format!(
            "{} ({} × {})",
            r.hardware.cpu_name,
            r.hardware.physical_cores.unwrap_or(0),
            r.hardware.logical_cores
        ),
    );
    line("overview.ram", format::bytes(lang, r.hardware.ram_total));
    if let Some(d) = &r.hardware.system_disk {
        line(
            "overview.disk",
            format!("{:?} · {}", d.kind, format::bytes(lang, d.total)),
        );
    }
    for g in &r.hardware.gpus {
        line("overview.gpu", g.name.clone());
    }
    line(
        "overview.ram_used",
        format::bytes(lang, r.snapshot.ram_used),
    );
    line(
        "overview.cpu_used",
        format::percent(lang, r.snapshot.cpu_percent),
    );
    line("overview.processes", r.snapshot.process_count.to_string());
    if let Some(n) = r.snapshot.running_services {
        line("overview.services", n.to_string());
    }
    line("overview.startup", enabled.to_string());
    match &r.snapshot.boot {
        Ok(b) => line("overview.boot", format::seconds_from_ms(lang, b.total_ms)),
        Err(_) => line("overview.boot", "—".into()),
    }
    println!();
    println!(
        "{}: {}",
        tr("cli.recommended"),
        tr(r.recommendation.profile.name_key())
    );
    for reason in &r.recommendation.reasons {
        println!("  • {}", tr(reason));
    }
    Ok(())
}

fn list(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let os = os(ctx)?;
    let j = journal(ctx)?;
    let mut rows = Vec::new();
    for t in tweaks::all() {
        let support = support_of(ctx, *t, &os);
        let status = t.status(&ctx.env.system).ok();
        let ours = j.applied_entry(t.id()).is_some();
        rows.push((t, support, status, ours));
    }
    if opts.json {
        let v: Vec<_> = rows
            .iter()
            .map(|(t, sup, st, ours)| {
                json!({
                    "id": t.id(),
                    "name": t.name(),
                    "category": format!("{:?}", t.category()).to_lowercase(),
                    "risk": format!("{:?}", t.risk()).to_lowercase(),
                    "supported": sup.is_supported(),
                    "status": st.map(|s| format!("{s:?}").to_lowercase()),
                    "applied_by_app": ours,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&v).map_err(|e| Failure::Other(e.into()))?
        );
        return Ok(());
    }
    for (t, sup, st, ours) in rows {
        let state = match &sup {
            Support::Unsupported { reason_key } => {
                tr_fmt("status.unsupported", &[("reason", &tr(reason_key))])
            }
            Support::Supported => status_text(st, ours),
        };
        println!(
            "{:<32} {:<8} {}  — {}",
            t.id(),
            tr(t.risk().name_key()),
            state,
            t.name()
        );
    }
    Ok(())
}

fn apply(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let ids = &opts.args[1..];
    if ids.is_empty() {
        return Err(Failure::Usage(tr("cli.need_ids")));
    }
    let os = os(ctx)?;
    let mut j = journal(ctx)?;
    let mut failed = 0;
    for id in ids {
        let t = find_tweak(id)?;
        if let Support::Unsupported { reason_key } = support_of(ctx, t, &os) {
            println!(
                "{}",
                tr_fmt(
                    "cli.skipped_unsupported",
                    &[("name", &t.name()), ("reason", &tr(reason_key))]
                )
            );
            continue;
        }
        if t.risk().needs_confirmation() {
            println!("{}\n{}", t.name(), t.description());
            for d in t.technical_details() {
                println!("  • {d}");
            }
            if !confirm(
                opts,
                &tr_fmt(
                    "cli.confirm_apply",
                    &[("name", &t.name()), ("risk", &tr(t.risk().name_key()))],
                ),
            ) {
                println!("{}", tr("cli.cancelled"));
                continue;
            }
        }
        match apply_one(&mut j, t) {
            Ok(e) => println!(
                "{}",
                tr_fmt(
                    "cli.applied",
                    &[("name", &t.name()), ("count", &e.changes.len().to_string())]
                )
            ),
            Err(e) => {
                failed += 1;
                println!(
                    "{}",
                    tr_fmt(
                        "tweak.failed_msg",
                        &[("name", &t.name()), ("error", &e.to_string())]
                    )
                );
            }
        }
    }
    if failed > 0 {
        return Err(Failure::Other(anyhow!(tr_fmt(
            "cli.some_failed",
            &[("count", &failed.to_string())]
        ))));
    }
    Ok(())
}

fn revert(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let mut j = journal(ctx)?;
    if opts.arg(1) == Some("--all") || opts.arg(1) == Some("all") {
        let n = j.applied_entries().len();
        if n == 0 {
            println!("{}", tr("cli.nothing_to_undo"));
            return Ok(());
        }
        if !confirm(
            opts,
            &tr_fmt("cli.confirm_revert_all", &[("count", &n.to_string())]),
        ) {
            println!("{}", tr("cli.cancelled"));
            return Ok(());
        }
        let results = j.revert_all();
        let failed = results
            .iter()
            .filter(|r| r.as_ref().map_or(true, |r| !r.is_complete()))
            .count();
        if failed == 0 {
            println!("{}", tr("undo.all_done"));
            return Ok(());
        }
        return Err(Failure::Other(anyhow!(tr_fmt(
            "undo.all_partial",
            &[("failed", &failed.to_string())]
        ))));
    }
    let ids = &opts.args[1..];
    if ids.is_empty() {
        return Err(Failure::Usage(tr("cli.need_ids")));
    }
    for id in ids {
        let name = tweaks::find(id).map_or_else(|| id.clone(), |t| t.name());
        let report = j.revert_tweak(id).map_err(|e| Failure::Other(e.into()))?;
        if report.is_complete() {
            println!("{}", tr_fmt("tweak.reverted_msg", &[("name", &name)]));
        } else {
            return Err(Failure::Other(anyhow!(tr_fmt(
                "undo.failed",
                &[("name", &name)]
            ))));
        }
    }
    Ok(())
}

fn profile(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let Some(which) = opts.arg(1) else {
        return Err(Failure::Usage(tr("cli.need_profile")));
    };
    let os = os(ctx)?;
    let selected: Vec<&'static dyn Tweak> = match which {
        "balanced" => suggestions(ProfileId::Balanced, &os),
        "gaming" => suggestions(ProfileId::Gaming, &os),
        "low-end" => suggestions(ProfileId::LowEnd, &os),
        "privacy" => suggestions(ProfileId::Privacy, &os),
        path => {
            let imported = ProfileFile::load(std::path::Path::new(path)).map_err(|e| {
                Failure::Other(anyhow!(tr_fmt(
                    "profiles.import_failed",
                    &[("error", &e.to_string())]
                )))
            })?;
            if !imported.unknown.is_empty() {
                println!(
                    "{}",
                    tr_fmt(
                        "profiles.imported_unknown",
                        &[("count", &imported.unknown.len().to_string())]
                    )
                );
            }
            imported.tweaks
        }
    };
    let selected: Vec<&'static dyn Tweak> = selected
        .into_iter()
        .filter(|t| support_of(ctx, *t, &os).is_supported())
        .collect();
    if selected.is_empty() {
        println!("{}", tr("cli.nothing_to_apply"));
        return Ok(());
    }
    for t in &selected {
        println!("  • {} ({})", t.name(), tr(t.risk().name_key()));
    }
    if !confirm(
        opts,
        &tr_fmt(
            "profiles.confirm_title",
            &[("count", &selected.len().to_string())],
        ),
    ) {
        println!("{}", tr("cli.cancelled"));
        return Ok(());
    }
    let mut j = journal(ctx)?;
    let options = BatchOptions {
        restore_point: opts.restore_point.then(|| ctx.paths.restore_state_file()),
        description: format!("{APP_NAME} – {APP_VERSION}"),
    };
    let report = apply_batch(&mut j, &os, &selected, &options, |e| match e {
        BatchEvent::Applied { tweak_id, .. } => {
            let n = tweaks::find(tweak_id).map_or_else(|| tweak_id.clone(), |t| t.name());
            println!("{}", tr_fmt("tweak.applied_msg", &[("name", &n)]));
        }
        BatchEvent::Failed { tweak_id, error } => {
            let n = tweaks::find(tweak_id).map_or_else(|| tweak_id.clone(), |t| t.name());
            println!(
                "{}",
                tr_fmt("tweak.failed_msg", &[("name", &n), ("error", error)])
            );
        }
        _ => {}
    });
    if let Some(rp) = &report.restore_point {
        println!("{rp:?}");
    }
    if report.failed.is_empty() {
        Ok(())
    } else {
        Err(Failure::Other(anyhow!(tr_fmt(
            "cli.some_failed",
            &[("count", &report.failed.len().to_string())]
        ))))
    }
}

fn startup_cmd(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let slow = startup::slow_start_records(200);
    let items = startup::scan(&ctx.env.system, &StartupFolders::detect(), &slow);
    match opts.arg(1) {
        None | Some("list") => {
            if opts.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&items).map_err(|e| Failure::Other(e.into()))?
                );
                return Ok(());
            }
            for i in &items {
                let state = if i.enabled {
                    tr("status.applied")
                } else {
                    tr("status.not_applied")
                };
                println!("{:<8} {:<32} {}", state, i.name, i.command);
            }
            Ok(())
        }
        Some(action @ ("enable" | "disable")) => {
            let name = opts
                .arg(2)
                .ok_or_else(|| Failure::Usage(tr("cli.need_name")))?;
            let item = items
                .iter()
                .find(|i| i.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| {
                    Failure::Other(anyhow!(tr_fmt("cli.unknown_startup", &[("name", name)])))
                })?;
            let mut j = journal(ctx)?;
            let enable = action == "enable";
            startup::set_enabled(&mut j, item, enable).map_err(|e| Failure::Other(e.into()))?;
            let key = if enable {
                "startup.changed_on"
            } else {
                "startup.changed_off"
            };
            println!("{}", tr_fmt(key, &[("name", &item.name)]));
            Ok(())
        }
        Some(other) => Err(Failure::Usage(tr_fmt(
            "cli.unknown_command",
            &[("cmd", other)],
        ))),
    }
}

fn target_name(t: CleanupTarget) -> &'static str {
    match t {
        CleanupTarget::UserTemp => "user-temp",
        CleanupTarget::WindowsTemp => "windows-temp",
        CleanupTarget::ThumbnailCache => "thumbnails",
        CleanupTarget::ErrorReports => "error-reports",
        CleanupTarget::RecycleBin => "recycle-bin",
        CleanupTarget::BrowserCache => "browser-cache",
        CleanupTarget::ShaderCache => "shader-cache",
    }
}

fn roots(ctx: &Ctx) -> CleanupRoots {
    let mut r = CleanupRoots::detect();
    if ctx.env.other_user.is_some() {
        r.recycle_bin_drives.clear();
    }
    r
}

fn cleanup_cmd(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let lang = i18n::language();
    let wanted: Vec<CleanupTarget> = match opts
        .args
        .iter()
        .skip(2)
        .find_map(|a| a.strip_prefix("--target="))
    {
        Some(list) => list
            .split(',')
            .map(|n| {
                CleanupTarget::ALL
                    .iter()
                    .copied()
                    .find(|t| target_name(*t) == n)
                    .ok_or_else(|| Failure::Usage(tr_fmt("cli.unknown_target", &[("name", n)])))
            })
            .collect::<Result<_, _>>()?,
        None => CleanupTarget::ALL.to_vec(),
    };
    let roots = roots(ctx);
    let now = SystemTime::now();
    let scans: Vec<_> = wanted
        .iter()
        .map(|t| cleanup::scan(*t, &roots, now))
        .collect();
    let total: u64 = scans.iter().map(|s| s.total_bytes).sum();
    for s in &scans {
        if let Some(t) = s.target {
            println!(
                "{:<14} {:>10}  {}",
                target_name(t),
                format::bytes(lang, s.total_bytes),
                tr_fmt("cleanup.files", &[("count", &s.item_count.to_string())])
            );
        }
    }
    println!(
        "{}",
        tr_fmt("cleanup.total", &[("size", &format::bytes(lang, total))])
    );
    match opts.arg(1) {
        None | Some("scan") => Ok(()),
        Some("run") => {
            if total == 0 {
                return Ok(());
            }
            if !confirm(
                opts,
                &tr_fmt(
                    "cleanup.confirm_title",
                    &[("size", &format::bytes(lang, total))],
                ),
            ) {
                println!("{}", tr("cli.cancelled"));
                return Ok(());
            }
            let mut r = CleanupResult::default();
            for s in &scans {
                r.add(&cleanup::clean(s));
            }
            print_cleanup(&r);
            Ok(())
        }
        Some(other) => Err(Failure::Usage(tr_fmt(
            "cli.unknown_command",
            &[("cmd", other)],
        ))),
    }
}

fn print_cleanup(r: &CleanupResult) {
    let lang = i18n::language();
    println!(
        "{}",
        tr_fmt(
            "cleanup.result",
            &[
                ("files", &r.deleted_files.to_string()),
                ("size", &format::bytes(lang, r.deleted_bytes))
            ]
        )
    );
    if r.skipped_locked > 0 {
        println!(
            "{}",
            tr_fmt(
                "cleanup.result_locked",
                &[("count", &r.skipped_locked.to_string())]
            )
        );
    }
}

fn journal_cmd(ctx: &Ctx, opts: &Opts) -> Result<(), Failure> {
    let j = journal(ctx)?;
    let entries: Vec<_> = j.applied_entries().into_iter().cloned().collect();
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&entries).map_err(|e| Failure::Other(e.into()))?
        );
        return Ok(());
    }
    if entries.is_empty() {
        println!("{}", tr("cli.nothing_to_undo"));
    }
    for e in entries {
        let name = tweaks::find(&e.tweak_id)
            .map(|t| t.name())
            .or(e.label.clone())
            .unwrap_or_else(|| e.tweak_id.clone());
        println!("{:<32} {}", e.tweak_id, name);
        for c in &e.changes {
            println!("    {}", c.describe());
        }
    }
    Ok(())
}

/// Non-interactive maintenance run (used by the scheduled task): cleans the
/// temp folders and error reports. Never touches the Recycle Bin, never
/// applies tweaks.
fn maintenance(ctx: &Ctx) -> Result<(), Failure> {
    let roots = roots(ctx);
    let now = SystemTime::now();
    let mut r = CleanupResult::default();
    for t in [
        CleanupTarget::UserTemp,
        CleanupTarget::WindowsTemp,
        CleanupTarget::ErrorReports,
    ] {
        r.add(&cleanup::clean(&cleanup::scan(t, &roots, now)));
    }
    tracing::info!(?r, "maintenance done");
    print_cleanup(&r);
    Ok(())
}
