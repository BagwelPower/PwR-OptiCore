//! Thin wrappers around operating-system APIs.
//!
//! This is the only module where `unsafe` is permitted. Every `unsafe` block
//! carries a `SAFETY:` comment explaining why it is sound.
//!
//! Each area (registry, services, scheduled tasks, power, restore points) is
//! a trait with a native Windows implementation and an in-memory
//! [`mock::MockSystem`]; tweaks only see the traits through [`System`], so
//! they can be tested without touching a real machine.
//!
//! On non-Windows hosts only the mock exists, so the core crate builds and
//! its tests run on any developer machine.
#![allow(unsafe_code)]

use std::sync::Arc;

pub mod acl;
pub mod apps;
pub mod battery;
pub mod com;
pub mod dialog;
pub mod error;
pub mod eventlog;
pub mod file_dialog;
pub mod http;
pub mod known_folders;
pub mod locale;
pub mod mock;
pub mod power;
pub mod registry;
pub mod restore;
pub mod services;
pub mod session;
pub mod shell;
pub mod spi;
pub mod storage;
pub mod tasks;

pub use error::{SysError, SysResult};

use apps::AppsBackend;
use power::PowerBackend;
use registry::RegistryBackend;
use restore::RestoreBackend;
use services::ServiceBackend;
use spi::SpiBackend;
use tasks::TaskBackend;

/// The set of backends a tweak works with.
#[derive(Clone)]
pub struct System {
    pub registry: Arc<dyn RegistryBackend>,
    pub services: Arc<dyn ServiceBackend>,
    pub tasks: Arc<dyn TaskBackend>,
    pub power: Arc<dyn PowerBackend>,
    pub restore: Arc<dyn RestoreBackend>,
    pub ui: Arc<dyn SpiBackend>,
    pub apps: Arc<dyn AppsBackend>,
}

impl System {
    /// The real machine. `user_sid` redirects the current-user hive to the
    /// signed-in user when the app runs as a different administrator (see
    /// [`session::detect_other_user`]).
    #[cfg(windows)]
    pub fn native(user_sid: Option<String>) -> Self {
        Self {
            registry: Arc::new(registry::NativeRegistry { user_sid }),
            services: Arc::new(services::NativeServices),
            tasks: Arc::new(tasks::NativeTasks),
            power: Arc::new(power::NativePower),
            restore: Arc::new(restore::NativeRestore),
            ui: Arc::new(spi::NativeSpi),
            apps: Arc::new(apps::NativeApps),
        }
    }

    /// Everything backed by one shared in-memory mock.
    pub fn mock(mock: &mock::MockSystem) -> Self {
        Self {
            registry: Arc::new(mock.clone()),
            services: Arc::new(mock.clone()),
            tasks: Arc::new(mock.clone()),
            power: Arc::new(mock.clone()),
            restore: Arc::new(mock.clone()),
            ui: Arc::new(mock.clone()),
            apps: Arc::new(mock.clone()),
        }
    }
}

impl std::fmt::Debug for System {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("System")
    }
}
