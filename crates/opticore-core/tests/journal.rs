//! Journal, rollback and revert behaviour against the mock backend.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use opticore_core::batch::{BatchOptions, SkipReason, apply_batch};
use opticore_core::journal::{Change, EntryState, Journal, Transaction, UndoOutcome};
use opticore_core::os::{Edition, OsInfo};
use opticore_core::profiles::ProfileId;
use opticore_core::sys::System;
use opticore_core::sys::mock::MockSystem;
use opticore_core::sys::power::Guid;
use opticore_core::sys::registry::{RegKey, RegValue};
use opticore_core::sys::services::{ServiceConfig, ServiceState, StartType};
use opticore_core::tweak::{Category, Risk, Support, Tweak, TweakStatus};
use opticore_core::{CoreError, Result};

fn temp_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "opticore-journal-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn key() -> RegKey {
    RegKey::hkcu(r"Software\Test\Tweak")
}
const SVC: &str = "DiagTrackTest";
const TASK: &str = r"\Microsoft\Windows\Test\Task";

fn auto() -> ServiceConfig {
    ServiceConfig {
        start_type: StartType::Automatic,
        delayed_auto_start: false,
    }
}
fn disabled() -> ServiceConfig {
    ServiceConfig {
        start_type: StartType::Disabled,
        delayed_auto_start: false,
    }
}

/// A tweak touching every kind of backend.
struct Example;

impl Tweak for Example {
    fn id(&self) -> &'static str {
        "test.example"
    }
    fn name(&self) -> String {
        "Example".into()
    }
    fn description(&self) -> String {
        String::new()
    }
    fn category(&self) -> Category {
        Category::Performance
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn profiles(&self) -> &'static [ProfileId] {
        &[ProfileId::Balanced]
    }
    fn support(&self, os: &OsInfo) -> Support {
        if os.edition == Edition::Home {
            Support::Unsupported {
                reason_key: "support.requires_pro",
            }
        } else {
            Support::Supported
        }
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        let reg = sys.registry.get_value(&key(), "Enabled")? == Some(RegValue::Dword(0));
        let svc = sys.services.config(SVC)?.map(|c| c.start_type) == Some(StartType::Disabled);
        let task = sys.tasks.is_enabled(TASK)? == Some(false);
        let power = sys.power.active_scheme()? == Guid::HIGH_PERFORMANCE;
        Ok(match (reg, svc, task, power) {
            (true, true, true, true) => TweakStatus::Applied,
            (false, false, false, false) => TweakStatus::NotApplied,
            _ => TweakStatus::Partial,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        tx.set_registry(&key(), "Enabled", RegValue::Dword(0))?;
        tx.set_service_config(SVC, disabled())?;
        tx.stop_service(SVC)?;
        tx.set_task_enabled(TASK, false)?;
        tx.set_active_power_scheme(Guid::HIGH_PERFORMANCE)?;
        Ok(())
    }
}

fn machine() -> MockSystem {
    MockSystem::new()
        .with_service(SVC, auto(), ServiceState::Running)
        .with_task(TASK, true)
}

fn pro() -> OsInfo {
    OsInfo::sample(22631, Edition::Pro)
}

#[test]
fn apply_status_revert_status() {
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();

    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::NotApplied);
    let entry = j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    assert_eq!(entry.state, EntryState::Applied);
    assert_eq!(entry.changes.len(), 5);
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::Applied);
    assert_eq!(m.service_state(SVC), Some(ServiceState::Stopped));

    let report = j.revert_tweak(Example.id()).unwrap();
    assert!(report.is_complete());
    assert_eq!(report.drifted().count(), 0);
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::NotApplied);
    // The service is running again, after its start type was restored.
    assert_eq!(m.service_state(SVC), Some(ServiceState::Running));
    // The key did not exist before: it is removed again.
    assert!(!sys.registry.key_exists(&key()).unwrap());
    assert_eq!(j.entries()[0].state, EntryState::Reverted);
}

#[test]
fn failure_midway_rolls_back_everything() {
    let m = machine();
    m.fail("set_enabled", TASK);
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();

    let err = j.apply(Example.id(), |tx| Example.apply(tx));
    assert!(err.is_err());
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::NotApplied);
    assert_eq!(m.service_state(SVC), Some(ServiceState::Running));
    let e = &j.entries()[0];
    assert_eq!(e.state, EntryState::RolledBack);
    assert!(e.error.as_deref().unwrap().contains("injected"));
    // The task change was recorded (write-ahead) but its undo finds the
    // original value: harmless.
    assert!(matches!(e.changes.last(), Some(Change::TaskEnabled { .. })));
    // Not "applied", so it can be applied again once the cause is fixed.
    m.clear_failures();
    assert!(j.apply(Example.id(), |tx| Example.apply(tx)).is_ok());
}

#[test]
fn nothing_changes_when_journal_cannot_be_written() {
    let m = machine();
    let sys = System::mock(&m);
    let dir = temp_dir();
    let mut j = Journal::open(&dir, sys.clone()).unwrap();
    // Make the journal directory unusable.
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, b"not a directory").unwrap();

    assert!(j.apply(Example.id(), |tx| Example.apply(tx)).is_err());
    assert!(m.log().is_empty(), "system was modified: {:?}", m.log());
    std::fs::remove_file(&dir).unwrap();
}

#[test]
fn double_apply_is_rejected() {
    let sys = System::mock(&machine());
    let mut j = Journal::open(temp_dir(), sys).unwrap();
    j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    let err = j.apply(Example.id(), |tx| Example.apply(tx)).unwrap_err();
    assert!(matches!(err, CoreError::Journal(_)));
}

#[test]
fn values_already_in_place_are_not_recorded() {
    let m = machine().with_value(&key(), "Enabled", RegValue::Dword(0));
    let mut j = Journal::open(temp_dir(), System::mock(&m)).unwrap();
    let e = j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    assert_eq!(e.changes.len(), 4);
    j.revert(&e.id).unwrap();
    // The pre-existing value is untouched.
    assert_eq!(
        m.clone().get_value_for_test(&key(), "Enabled"),
        Some(RegValue::Dword(0))
    );
}

trait GetForTest {
    fn get_value_for_test(self, key: &RegKey, name: &str) -> Option<RegValue>;
}
impl GetForTest for MockSystem {
    fn get_value_for_test(self, key: &RegKey, name: &str) -> Option<RegValue> {
        use opticore_core::sys::registry::RegistryBackend;
        self.get_value(key, name).unwrap()
    }
}

#[test]
fn previous_value_and_type_are_restored_exactly() {
    let m = machine().with_value(&key(), "Enabled", RegValue::String("legacy".into()));
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    j.revert_tweak(Example.id()).unwrap();
    assert_eq!(
        sys.registry.get_value(&key(), "Enabled").unwrap(),
        Some(RegValue::String("legacy".into()))
    );
    assert!(sys.registry.key_exists(&key()).unwrap());
}

#[test]
fn drift_is_reported_and_original_restored() {
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    // Someone else changes the value afterwards.
    sys.registry
        .set_value(&key(), "Enabled", &RegValue::Dword(7))
        .unwrap();
    let report = j.revert_tweak(Example.id()).unwrap();
    assert_eq!(report.drifted().count(), 1);
    assert_eq!(sys.registry.get_value(&key(), "Enabled").unwrap(), None);
}

#[test]
fn failed_revert_keeps_entry_applied_and_can_be_retried() {
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    m.fail("set_config", SVC);
    let report = j.revert_tweak(Example.id()).unwrap();
    assert!(!report.is_complete());
    assert!(
        report
            .steps
            .iter()
            .any(|s| matches!(s.outcome, UndoOutcome::Failed(_)))
    );
    assert!(j.applied_entry(Example.id()).is_some());

    m.clear_failures();
    let report = j.revert_tweak(Example.id()).unwrap();
    assert!(report.is_complete());
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::NotApplied);
}

#[test]
fn journal_survives_restart_and_reverts_from_disk() {
    let m = machine();
    let sys = System::mock(&m);
    let dir = temp_dir();
    {
        let mut j = Journal::open(&dir, sys.clone()).unwrap();
        j.apply(Example.id(), |tx| Example.apply(tx)).unwrap();
    }
    let mut j = Journal::open(&dir, sys.clone()).unwrap();
    assert_eq!(j.entries().len(), 1);
    assert!(j.applied_entry(Example.id()).is_some());
    j.revert_tweak(Example.id()).unwrap();
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::NotApplied);
}

#[test]
fn interrupted_apply_is_recovered_at_start() {
    let m = machine();
    let sys = System::mock(&m);
    let dir = temp_dir();
    {
        let mut j = Journal::open(&dir, sys.clone()).unwrap();
        // Simulate a crash: the closure panics after two changes.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = j.apply(Example.id(), |tx| {
                tx.set_registry(&key(), "Enabled", RegValue::Dword(0))?;
                tx.set_service_config(SVC, disabled())?;
                panic!("simulated crash");
            });
        }));
        assert!(r.is_err());
    }
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::Partial);

    let mut j = Journal::open(&dir, sys.clone()).unwrap();
    assert_eq!(j.entries()[0].state, EntryState::InProgress);
    let reports = j.recover();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].is_complete());
    assert_eq!(j.entries()[0].state, EntryState::RolledBack);
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::NotApplied);
}

#[test]
fn corrupt_entries_are_reported_not_deleted() {
    let dir = temp_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("garbage.json");
    std::fs::write(&bad, "{").unwrap();
    let j = Journal::open(&dir, System::mock(&machine())).unwrap();
    assert_eq!(j.unreadable_files(), std::slice::from_ref(&bad));
    assert!(bad.exists());
}

#[test]
fn power_scheme_duplication_is_undone() {
    let m = MockSystem::new();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    j.apply("test.ultimate", |tx| {
        let g = tx.duplicate_power_scheme(Guid::ULTIMATE_PERFORMANCE)?;
        tx.set_active_power_scheme(g)
    })
    .unwrap();
    assert_eq!(sys.power.list_schemes().unwrap().len(), 4);
    j.revert_tweak("test.ultimate").unwrap();
    assert_eq!(sys.power.active_scheme().unwrap(), Guid::BALANCED);
    assert_eq!(sys.power.list_schemes().unwrap().len(), 3);
}

#[test]
fn revert_all_undoes_newest_first() {
    let m = machine();
    let sys = System::mock(&m);
    let mut j = Journal::open(temp_dir(), sys.clone()).unwrap();
    j.apply("test.a", |tx| {
        tx.set_registry(&key(), "A", RegValue::Dword(1))
    })
    .unwrap();
    j.apply("test.b", |tx| {
        tx.set_registry(&key(), "A", RegValue::Dword(2))
    })
    .unwrap();
    let results = j.revert_all();
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.as_ref().unwrap().is_complete()));
    assert_eq!(results[0].as_ref().unwrap().tweak_id, "test.b");
    assert_eq!(sys.registry.get_value(&key(), "A").unwrap(), None);
}

#[test]
fn invalid_tweak_ids_are_rejected() {
    let mut j = Journal::open(temp_dir(), System::mock(&machine())).unwrap();
    assert!(j.apply("../../evil", |_| Ok(())).is_err());
}

#[test]
fn batch_skips_unsupported_and_isolates_failures() {
    struct Failing;
    impl Tweak for Failing {
        fn id(&self) -> &'static str {
            "test.failing"
        }
        fn name(&self) -> String {
            String::new()
        }
        fn description(&self) -> String {
            String::new()
        }
        fn category(&self) -> Category {
            Category::Privacy
        }
        fn risk(&self) -> Risk {
            Risk::Low
        }
        fn profiles(&self) -> &'static [ProfileId] {
            &[]
        }
        fn support(&self, _: &OsInfo) -> Support {
            Support::Supported
        }
        fn status(&self, _: &System) -> Result<TweakStatus> {
            Ok(TweakStatus::Unknown)
        }
        fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
            tx.set_registry(&key(), "F", RegValue::Dword(1))?;
            tx.set_service_config("NoSuchService", disabled())
        }
    }

    let m = machine().with_restore_result(Ok(42));
    let sys = System::mock(&m);
    let dir = temp_dir();
    let mut j = Journal::open(dir.join("journal"), sys.clone()).unwrap();
    let opts = BatchOptions {
        restore_point: Some(dir.join("restore.json")),
        description: "PwR OptiCore".into(),
    };
    let mut events = Vec::new();
    let report = apply_batch(&mut j, &pro(), &[&Failing, &Example], &opts, |e| {
        events.push(format!("{e:?}"))
    });
    assert_eq!(report.applied.len(), 1);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(
        sys.registry.get_value(&key(), "F").unwrap(),
        None,
        "failed tweak rolled back"
    );
    assert_eq!(Example.status(&sys).unwrap(), TweakStatus::Applied);
    assert_eq!(m.restore_log(), vec!["begin PwR OptiCore", "end 42"]);
    assert!(events.len() >= 5);

    // Home edition: Example is skipped as unsupported; Failing is retried.
    let home = OsInfo::sample(19045, Edition::Home);
    let report = apply_batch(&mut j, &home, &[&Example], &opts, |_| {});
    assert_eq!(
        report.skipped,
        vec![("test.example".to_owned(), SkipReason::Unsupported)]
    );
    let report = apply_batch(&mut j, &pro(), &[&Example], &opts, |_| {});
    assert_eq!(
        report.skipped,
        vec![("test.example".to_owned(), SkipReason::AlreadyApplied)]
    );
}
