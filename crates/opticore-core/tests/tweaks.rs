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

/// A Windows 11 Pro machine in its default state.
fn machine() -> MockSystem {
    MockSystem::new().with_value(
        &RegKey::hkcu(tweaks::game_mode::KEY),
        tweaks::game_mode::VALUE,
        RegValue::Dword(0),
    )
}

fn os() -> OsInfo {
    OsInfo::sample(22631, Edition::Pro)
}

#[test]
fn every_tweak_applies_and_reverts() {
    for tweak in tweaks::all() {
        let m = machine();
        let sys = System::mock(&m);
        let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
        assert!(tweak.support(&os()).is_supported(), "{}", tweak.id());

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
