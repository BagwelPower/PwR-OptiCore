//! In-memory implementation of every backend, for tests and for running
//! the UI on a machine where nothing must be changed.
//!
//! Failures can be injected to test rollback paths.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

use super::apps::{AppsBackend, InstalledApp};
use super::error::{SysError, SysResult};
use super::power::{Guid, PowerBackend, PowerScheme};
use super::registry::{Hive, RegKey, RegValue, RegistryBackend};
use super::restore::{RestoreBackend, RestoreFailure};
use super::services::{ServiceBackend, ServiceConfig, ServiceInfo, ServiceState};
use super::spi::{SpiBackend, UiEffect};
use super::tasks::{TaskBackend, TaskInfo, TriggerKind};

type KeyId = (Hive, String);

#[derive(Debug, Default)]
struct State {
    /// key -> (lower-case value name -> (original name, value))
    keys: BTreeMap<KeyId, BTreeMap<String, (String, RegValue)>>,
    services: HashMap<String, (ServiceConfig, ServiceState)>,
    tasks: HashMap<String, bool>,
    /// lower-case path -> (original path, program, triggers)
    task_info: HashMap<String, (String, Option<String>, Vec<TriggerKind>)>,
    /// lower-case name -> (original name, display name, binary)
    service_info: HashMap<String, (String, String, String)>,
    task_xml: HashMap<String, String>,
    apps: Vec<InstalledApp>,
    schemes: Vec<PowerScheme>,
    active_scheme: Option<Guid>,
    next_guid: u128,
    restore: Option<Result<i64, RestoreFailure>>,
    restore_log: Vec<String>,
    /// UI effects explicitly set; unset ones read as enabled (Windows default).
    effects: HashMap<UiEffect, bool>,
    /// Operations that must fail, matched against "op:target" strings.
    failures: BTreeSet<String>,
    /// Every mutating operation, in order.
    log: Vec<String>,
}

/// Cheap to clone; all clones share the same state.
#[derive(Debug, Clone, Default)]
pub struct MockSystem {
    state: Arc<Mutex<State>>,
}

impl MockSystem {
    pub fn new() -> Self {
        let m = Self::default();
        {
            let mut s = m.lock();
            s.schemes = vec![
                PowerScheme {
                    guid: Guid::BALANCED,
                    name: "Balanced".into(),
                },
                PowerScheme {
                    guid: Guid::HIGH_PERFORMANCE,
                    name: "High performance".into(),
                },
                PowerScheme {
                    guid: Guid::POWER_SAVER,
                    name: "Power saver".into(),
                },
            ];
            s.active_scheme = Some(Guid::BALANCED);
            s.next_guid = 0x1000;
            s.restore = Some(Ok(1));
        }
        m
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    // ---- setup helpers -------------------------------------------------

    pub fn with_value(self, key: &RegKey, name: &str, value: RegValue) -> Self {
        self.insert_value(key, name, value);
        self
    }

    pub fn insert_value(&self, key: &RegKey, name: &str, value: RegValue) {
        let mut s = self.lock();
        Self::create_key_chain(&mut s, key);
        s.keys
            .entry(key.normalized())
            .or_default()
            .insert(name.to_lowercase(), (name.to_owned(), value));
    }

    pub fn with_key(self, key: &RegKey) -> Self {
        Self::create_key_chain(&mut self.lock(), key);
        self
    }

    pub fn with_service(self, name: &str, config: ServiceConfig, state: ServiceState) -> Self {
        self.lock()
            .services
            .insert(name.to_lowercase(), (config, state));
        self
    }

    /// A third-party task with its program and triggers (listed by
    /// `list_third_party` unless it is under `\Microsoft`).
    pub fn with_task_info(
        self,
        path: &str,
        enabled: bool,
        program: Option<&str>,
        triggers: &[TriggerKind],
    ) -> Self {
        {
            let mut s = self.lock();
            s.tasks.insert(path.to_lowercase(), enabled);
            s.task_info.insert(
                path.to_lowercase(),
                (
                    path.to_owned(),
                    program.map(str::to_owned),
                    triggers.to_vec(),
                ),
            );
        }
        self
    }

    /// A service with display name and program (listed by `list`).
    pub fn with_service_info(
        self,
        name: &str,
        display: &str,
        binary: &str,
        config: ServiceConfig,
        state: ServiceState,
    ) -> Self {
        {
            let mut s = self.lock();
            s.services.insert(name.to_lowercase(), (config, state));
            s.service_info.insert(
                name.to_lowercase(),
                (name.to_owned(), display.to_owned(), binary.to_owned()),
            );
        }
        self
    }

    pub fn with_task(self, path: &str, enabled: bool) -> Self {
        self.lock().tasks.insert(path.to_lowercase(), enabled);
        self
    }

    /// Removes a power scheme from the list (e.g. Modern Standby laptops
    /// that only expose Balanced).
    pub fn without_scheme(self, guid: Guid) -> Self {
        self.lock().schemes.retain(|p| p.guid != guid);
        self
    }

    /// Adds an installed packaged app (`name` is the package name).
    pub fn with_app(self, name: &str, display: &str) -> Self {
        self.lock().apps.push(InstalledApp {
            name: name.into(),
            family: format!("{name}_8wekyb3d8bbwe"),
            full_name: format!("{name}_1.0.0.0_x64__8wekyb3d8bbwe"),
            display_name: display.into(),
            publisher: "CN=Microsoft Corporation".into(),
        });
        self
    }

    pub fn with_restore_result(self, r: Result<i64, RestoreFailure>) -> Self {
        self.lock().restore = Some(r);
        self
    }

    /// Makes an operation fail. `op` is one of `set_value`, `delete_value`,
    /// `set_config`, `stop`, `start`, `set_enabled`, `set_active_scheme`,
    /// `duplicate_scheme`, `delete_scheme`; `target` is the key\value name,
    /// service, task path or GUID.
    pub fn fail(&self, op: &str, target: &str) {
        self.lock()
            .failures
            .insert(format!("{op}:{}", target.to_lowercase()));
    }

    pub fn clear_failures(&self) {
        self.lock().failures.clear();
    }

    /// Mutating operations performed so far.
    pub fn log(&self) -> Vec<String> {
        self.lock().log.clone()
    }

    pub fn restore_log(&self) -> Vec<String> {
        self.lock().restore_log.clone()
    }

    pub fn service_state(&self, name: &str) -> Option<ServiceState> {
        self.lock().services.get(&name.to_lowercase()).map(|s| s.1)
    }

    fn create_key_chain(s: &mut State, key: &RegKey) {
        let mut k = Some(key.clone());
        while let Some(cur) = k {
            s.keys.entry(cur.normalized()).or_default();
            k = cur.parent();
        }
    }

    fn check(s: &mut State, op: &str, target: &str) -> SysResult<()> {
        let id = format!("{op}:{}", target.to_lowercase());
        if s.failures.contains(&id) {
            return Err(SysError::Os {
                op: "mock",
                target: target.into(),
                code: 5,
                message: format!("injected failure for {id}"),
            });
        }
        s.log.push(format!("{op} {target}"));
        Ok(())
    }
}

impl RegistryBackend for MockSystem {
    fn get_value(&self, key: &RegKey, name: &str) -> SysResult<Option<RegValue>> {
        Ok(self
            .lock()
            .keys
            .get(&key.normalized())
            .and_then(|vals| vals.get(&name.to_lowercase()))
            .map(|(_, v)| v.clone()))
    }

    fn set_value(&self, key: &RegKey, name: &str, value: &RegValue) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "set_value", &format!("{key}\\{name}"))?;
        Self::create_key_chain(&mut s, key);
        s.keys
            .entry(key.normalized())
            .or_default()
            .insert(name.to_lowercase(), (name.to_owned(), value.clone()));
        Ok(())
    }

    fn delete_value(&self, key: &RegKey, name: &str) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "delete_value", &format!("{key}\\{name}"))?;
        if let Some(vals) = s.keys.get_mut(&key.normalized()) {
            vals.remove(&name.to_lowercase());
        }
        Ok(())
    }

    fn key_exists(&self, key: &RegKey) -> SysResult<bool> {
        Ok(self.lock().keys.contains_key(&key.normalized()))
    }

    fn delete_key_if_empty(&self, key: &RegKey) -> SysResult<bool> {
        let mut s = self.lock();
        let id = key.normalized();
        let Some(vals) = s.keys.get(&id) else {
            return Ok(false);
        };
        let prefix = format!("{}\\", id.1);
        let has_children = s
            .keys
            .keys()
            .any(|(h, p)| *h == id.0 && p.starts_with(&prefix));
        if !vals.is_empty() || has_children {
            return Ok(false);
        }
        Self::check(&mut s, "delete_key", &key.to_string())?;
        s.keys.remove(&id);
        Ok(true)
    }

    fn list_values(&self, key: &RegKey) -> SysResult<Vec<(String, RegValue)>> {
        Ok(self
            .lock()
            .keys
            .get(&key.normalized())
            .map(|vals| vals.values().cloned().collect())
            .unwrap_or_default())
    }

    fn list_subkeys(&self, key: &RegKey) -> SysResult<Vec<String>> {
        let s = self.lock();
        let (hive, path) = key.normalized();
        let prefix = format!("{path}\\");
        Ok(s.keys
            .keys()
            .filter(|(h, p)| {
                *h == hive && p.starts_with(&prefix) && !p[prefix.len()..].contains('\\')
            })
            .map(|(_, p)| p[prefix.len()..].to_owned())
            .collect())
    }
}

impl ServiceBackend for MockSystem {
    fn list(&self) -> SysResult<Vec<ServiceInfo>> {
        let s = self.lock();
        let mut out: Vec<ServiceInfo> = s
            .service_info
            .iter()
            .filter_map(|(k, (name, display, binary))| {
                s.services.get(k).map(|(config, state)| ServiceInfo {
                    name: name.clone(),
                    display_name: display.clone(),
                    binary: binary.clone(),
                    config: *config,
                    running: *state == ServiceState::Running,
                })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn config(&self, name: &str) -> SysResult<Option<ServiceConfig>> {
        Ok(self.lock().services.get(&name.to_lowercase()).map(|s| s.0))
    }

    fn set_config(&self, name: &str, config: &ServiceConfig) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "set_config", name)?;
        match s.services.get_mut(&name.to_lowercase()) {
            Some(entry) => {
                entry.0 = *config;
                Ok(())
            }
            None => Err(SysError::NotFound {
                target: name.into(),
            }),
        }
    }

    fn state(&self, name: &str) -> SysResult<ServiceState> {
        self.lock()
            .services
            .get(&name.to_lowercase())
            .map(|s| s.1)
            .ok_or_else(|| SysError::NotFound {
                target: name.into(),
            })
    }

    fn stop(&self, name: &str) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "stop", name)?;
        match s.services.get_mut(&name.to_lowercase()) {
            Some(entry) => {
                entry.1 = ServiceState::Stopped;
                Ok(())
            }
            None => Err(SysError::NotFound {
                target: name.into(),
            }),
        }
    }

    fn start(&self, name: &str) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "start", name)?;
        match s.services.get_mut(&name.to_lowercase()) {
            Some(entry) => {
                entry.1 = ServiceState::Running;
                Ok(())
            }
            None => Err(SysError::NotFound {
                target: name.into(),
            }),
        }
    }

    fn running_count(&self) -> SysResult<usize> {
        Ok(self.running())
    }
}

impl MockSystem {
    fn running(&self) -> usize {
        self.lock()
            .services
            .values()
            .filter(|s| s.1 == ServiceState::Running)
            .count()
    }
}

impl TaskBackend for MockSystem {
    fn list_third_party(&self) -> SysResult<Vec<TaskInfo>> {
        let s = self.lock();
        let mut out: Vec<TaskInfo> = s
            .task_info
            .iter()
            .filter(|(k, _)| !k.starts_with("\\microsoft\\"))
            .filter_map(|(k, (path, program, triggers))| {
                s.tasks.get(k).map(|&enabled| TaskInfo {
                    path: path.clone(),
                    enabled,
                    program: program.clone(),
                    triggers: triggers.clone(),
                })
            })
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    fn is_enabled(&self, path: &str) -> SysResult<Option<bool>> {
        Ok(self.lock().tasks.get(&path.to_lowercase()).copied())
    }

    fn set_enabled(&self, path: &str, enabled: bool) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "set_enabled", path)?;
        match s.tasks.get_mut(&path.to_lowercase()) {
            Some(e) => {
                *e = enabled;
                Ok(())
            }
            None => Err(SysError::NotFound {
                target: path.into(),
            }),
        }
    }

    fn register_xml(&self, name: &str, xml: &str) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "register_task", name)?;
        if s.tasks.contains_key(&name.to_lowercase()) {
            return Err(SysError::Os {
                op: "register task",
                target: name.into(),
                code: 183,
                message: "already exists".into(),
            });
        }
        s.tasks.insert(name.to_lowercase(), true);
        s.task_xml.insert(name.to_lowercase(), xml.to_owned());
        Ok(())
    }

    fn delete(&self, name: &str) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "delete_task", name)?;
        s.tasks.remove(&name.to_lowercase());
        s.task_xml.remove(&name.to_lowercase());
        Ok(())
    }
}

impl MockSystem {
    pub fn task_xml(&self, name: &str) -> Option<String> {
        self.lock().task_xml.get(&name.to_lowercase()).cloned()
    }
}

impl PowerBackend for MockSystem {
    fn active_scheme(&self) -> SysResult<Guid> {
        self.lock().active_scheme.ok_or_else(|| SysError::NotFound {
            target: "active scheme".into(),
        })
    }

    fn set_active_scheme(&self, guid: Guid) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "set_active_scheme", &guid.to_string())?;
        if !s.schemes.iter().any(|p| p.guid == guid) {
            return Err(SysError::NotFound {
                target: guid.to_string(),
            });
        }
        s.active_scheme = Some(guid);
        Ok(())
    }

    fn list_schemes(&self) -> SysResult<Vec<PowerScheme>> {
        Ok(self.lock().schemes.clone())
    }

    fn duplicate_scheme(&self, source: Guid) -> SysResult<Guid> {
        let mut s = self.lock();
        Self::check(&mut s, "duplicate_scheme", &source.to_string())?;
        let name = s
            .schemes
            .iter()
            .find(|p| p.guid == source)
            .map(|p| p.name.clone())
            .or_else(|| template_name(source).map(str::to_owned))
            .ok_or_else(|| SysError::NotFound {
                target: source.to_string(),
            })?;
        s.next_guid += 1;
        let guid = Guid(s.next_guid);
        s.schemes.push(PowerScheme { guid, name });
        Ok(guid)
    }

    fn scheme_name(&self, guid: Guid) -> SysResult<Option<String>> {
        let listed = self
            .lock()
            .schemes
            .iter()
            .find(|p| p.guid == guid)
            .map(|p| p.name.clone());
        Ok(listed.or_else(|| template_name(guid).map(str::to_owned)))
    }

    fn delete_scheme(&self, guid: Guid) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "delete_scheme", &guid.to_string())?;
        if s.active_scheme == Some(guid) {
            return Err(SysError::Os {
                op: "delete scheme",
                target: guid.to_string(),
                code: 5,
                message: "cannot delete the active scheme".into(),
            });
        }
        s.schemes.retain(|p| p.guid != guid);
        Ok(())
    }
}

impl RestoreBackend for MockSystem {
    fn begin(&self, description: &str) -> Result<i64, RestoreFailure> {
        let mut s = self.lock();
        s.restore_log.push(format!("begin {description}"));
        s.restore.clone().unwrap_or(Ok(1))
    }
    fn end(&self, sequence: i64) -> Result<(), RestoreFailure> {
        self.lock().restore_log.push(format!("end {sequence}"));
        Ok(())
    }
    fn cancel(&self, sequence: i64) -> Result<(), RestoreFailure> {
        self.lock().restore_log.push(format!("cancel {sequence}"));
        Ok(())
    }
}

impl SpiBackend for MockSystem {
    fn get(&self, effect: UiEffect) -> SysResult<bool> {
        Ok(self.lock().effects.get(&effect).copied().unwrap_or(true))
    }
    fn set(&self, effect: UiEffect, on: bool) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "set_effect", &format!("{effect:?}"))?;
        s.effects.insert(effect, on);
        Ok(())
    }
}

/// Built-in schemes that exist even when hidden from the list.
fn template_name(guid: Guid) -> Option<&'static str> {
    match guid {
        Guid::ULTIMATE_PERFORMANCE => Some("Ultimate Performance"),
        Guid::HIGH_PERFORMANCE => Some("High performance"),
        Guid::BALANCED => Some("Balanced"),
        Guid::POWER_SAVER => Some("Power saver"),
        _ => None,
    }
}

impl AppsBackend for MockSystem {
    fn list(&self) -> SysResult<Vec<InstalledApp>> {
        Ok(self.lock().apps.clone())
    }
    fn remove(&self, full_name: &str) -> SysResult<()> {
        let mut s = self.lock();
        Self::check(&mut s, "remove_app", full_name)?;
        let before = s.apps.len();
        s.apps.retain(|a| a.full_name != full_name);
        if s.apps.len() == before {
            return Err(SysError::NotFound {
                target: full_name.into(),
            });
        }
        Ok(())
    }
}
