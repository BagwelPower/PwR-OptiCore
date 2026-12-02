//! Every catalogue tweak: apply → status Applied → revert → original status
//! (PROJE.md §8), plus catalogue-wide checks.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use opticore_core::batch::apply_one;
use opticore_core::i18n::{Language, tr_in};
use opticore_core::journal::Journal;
use opticore_core::os::{Edition, OsInfo};
use opticore_core::sys::System;
use opticore_core::sys::mock::MockSystem;
use opticore_core::sys::power::Guid;
use opticore_core::sys::registry::{RegKey, RegValue};
use opticore_core::sys::services::{ServiceConfig, ServiceState, StartType};
use opticore_core::tweak::{TweakStatus, is_valid_id};
use opticore_core::tweaks;

fn temp_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "opticore-tweaks-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// A Windows 11 machine in its default state.
fn machine() -> MockSystem {
    let mut m = MockSystem::new()
        .with_value(
            &RegKey::hkcu(tweaks::game_mode::KEY),
            tweaks::game_mode::VALUE,
            RegValue::Dword(0),
        )
        .with_service(
            tweaks::privacy::DIAGTRACK,
            ServiceConfig {
                start_type: StartType::Automatic,
                delayed_auto_start: false,
            },
            ServiceState::Running,
        );
    for svc in ["MapsBroker", "PcaSvc"] {
        m = m.with_service(
            svc,
            ServiceConfig {
                start_type: StartType::Automatic,
                delayed_auto_start: true,
            },
            ServiceState::Running,
        );
    }
    // One telemetry task is missing, as on newer builds.
    for t in &tweaks::privacy::TELEMETRY_TASKS[..3] {
        m = m.with_task(t, true);
    }
    m
}

fn os() -> OsInfo {
    OsInfo::sample(22631, Edition::Pro)
}

#[test]
fn every_tweak_applies_and_reverts() {
    tweaks::maintenance::setup_for_tests();
    let enterprise = OsInfo::sample(22631, Edition::Enterprise);
    let win10 = OsInfo::sample(19045, Edition::Pro);
    for tweak in tweaks::all() {
        let m = machine();
        let sys = System::mock(&m);
        let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
        assert!(
            tweak.support(&os()).is_supported()
                || tweak.support(&enterprise).is_supported()
                || tweak.support(&win10).is_supported(),
            "{} is supported nowhere",
            tweak.id()
        );

        let before = tweak.status(&sys).unwrap();
        assert_ne!(
            before,
            TweakStatus::Applied,
            "{} already applied on a default machine",
            tweak.id()
        );

        let entry = apply_one(&mut j, *tweak).unwrap();
        assert!(!entry.changes.is_empty(), "{} changed nothing", tweak.id());
        assert_eq!(
            tweak.status(&sys).unwrap(),
            TweakStatus::Applied,
            "{} after apply",
            tweak.id()
        );

        let report = j.revert_tweak(tweak.id()).unwrap();
        assert!(report.is_complete(), "{} revert incomplete", tweak.id());
        assert_eq!(
            tweak.status(&sys).unwrap(),
            before,
            "{} after revert",
            tweak.id()
        );
    }
}

#[test]
fn catalogue_is_consistent() {
    let docs =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/TWEAKS.md"))
            .unwrap();
    let mut ids = HashSet::new();
    for t in tweaks::all() {
        assert!(is_valid_id(t.id()), "{}", t.id());
        assert!(ids.insert(t.id()), "duplicate id {}", t.id());
        assert!(
            docs.contains(&format!("### {}", t.id())),
            "{} is not documented in docs/TWEAKS.md",
            t.id()
        );
        assert!(
            !t.technical_details().is_empty(),
            "{} has no technical details",
            t.id()
        );
        for lang in Language::ALL {
            // A missing key is returned unchanged.
            assert_ne!(
                tr_in(lang, t.category().name_key()),
                t.category().name_key()
            );
            assert_ne!(tr_in(lang, t.risk().name_key()), t.risk().name_key());
        }
    }
}

#[test]
fn hidden_high_performance_plan_is_created_and_removed() {
    let m = machine().without_scheme(Guid::HIGH_PERFORMANCE);
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    let t = tweaks::find("power.high_performance").unwrap();
    apply_one(&mut j, t).unwrap();
    assert_eq!(sys.power.list_schemes().unwrap().len(), 3);
    assert_ne!(sys.power.active_scheme().unwrap(), Guid::BALANCED);
    j.revert_tweak(t.id()).unwrap();
    assert_eq!(sys.power.active_scheme().unwrap(), Guid::BALANCED);
    assert_eq!(sys.power.list_schemes().unwrap().len(), 2);
}

#[test]
fn power_plans_are_mutually_exclusive() {
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    let high = tweaks::find("power.high_performance").unwrap();
    let ultimate = tweaks::find("power.ultimate_performance").unwrap();
    apply_one(&mut j, high).unwrap();
    apply_one(&mut j, ultimate).unwrap();
    assert!(
        j.applied_entry(high.id()).is_none(),
        "high must be undone first"
    );
    assert_eq!(ultimate.status(&sys).unwrap(), TweakStatus::Applied);
    // Undoing Ultimate returns to the user's original plan, not High.
    j.revert_tweak(ultimate.id()).unwrap();
    assert_eq!(sys.power.active_scheme().unwrap(), Guid::BALANCED);
    assert_eq!(sys.power.list_schemes().unwrap().len(), 3);
}

#[test]
fn unsupported_on_old_builds() {
    let old = OsInfo::sample(16299, Edition::Home);
    assert!(
        !tweaks::find("power.ultimate_performance")
            .unwrap()
            .support(&old)
            .is_supported()
    );
    assert!(
        tweaks::find("performance.game_mode")
            .unwrap()
            .support(&old)
            .is_supported()
    );
}

#[test]
fn every_tweak_is_translated() {
    for lang in Language::ALL {
        opticore_core::i18n::set_language(lang);
        for t in tweaks::all() {
            assert!(
                !t.name().starts_with("tweak."),
                "{} name untranslated in {lang:?}",
                t.id()
            );
            assert!(
                !t.description().starts_with("tweak."),
                "{} description untranslated",
                t.id()
            );
        }
    }
}

#[test]
fn exactly_one_telemetry_level_per_edition() {
    for edition in [
        Edition::Home,
        Edition::Pro,
        Edition::Enterprise,
        Edition::Education,
    ] {
        let os = OsInfo::sample(22631, edition);
        let offered: Vec<_> = tweaks::all()
            .iter()
            .filter(|t| {
                t.id().starts_with("privacy.telemetry_") && t.id() != "privacy.telemetry_tasks"
            })
            .filter(|t| t.support(&os).is_supported())
            .map(|t| t.id())
            .collect();
        let expected = if edition.is_enterprise_class() {
            "privacy.telemetry_off"
        } else {
            "privacy.telemetry_required"
        };
        assert_eq!(offered, vec![expected], "{edition:?}");
    }
}

#[test]
fn diagtrack_restarts_after_undo_and_missing_tasks_are_skipped() {
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    apply_one(&mut j, tweaks::find("privacy.diagtrack_service").unwrap()).unwrap();
    assert_eq!(
        m.service_state(tweaks::privacy::DIAGTRACK),
        Some(ServiceState::Stopped)
    );
    j.revert_tweak("privacy.diagtrack_service").unwrap();
    assert_eq!(
        m.service_state(tweaks::privacy::DIAGTRACK),
        Some(ServiceState::Running)
    );

    let e = apply_one(&mut j, tweaks::find("privacy.telemetry_tasks").unwrap()).unwrap();
    assert_eq!(e.changes.len(), 3);
}

#[test]
fn maintenance_task_is_created_and_deleted_and_never_overwrites() {
    tweaks::maintenance::setup_for_tests();
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    let t = tweaks::find("maintenance.weekly_cleanup").unwrap();
    apply_one(&mut j, t).unwrap();
    let xml = m.task_xml(tweaks::maintenance::TASK_NAME).unwrap();
    assert!(xml.contains("pwr-opticore-cli.exe"));
    j.revert_tweak(t.id()).unwrap();
    assert!(m.task_xml(tweaks::maintenance::TASK_NAME).is_none());

    // A task with that name that the app did not create is left alone.
    let m = machine().with_task(tweaks::maintenance::TASK_NAME, true);
    let mut j = Journal::open(temp_dir(), System::mock(&m)).unwrap();
    assert!(apply_one(&mut j, t).is_err());
    assert_eq!(m.clone().get_task_for_test(), Some(true));
}

trait TaskForTest {
    fn get_task_for_test(self) -> Option<bool>;
}
impl TaskForTest for MockSystem {
    fn get_task_for_test(self) -> Option<bool> {
        use opticore_core::sys::tasks::TaskBackend;
        self.is_enabled(tweaks::maintenance::TASK_NAME).unwrap()
    }
}
