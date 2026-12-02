//! Core business logic for PwR OptiCore.
//!
//! This crate has no UI dependency. Everything that touches the operating
//! system goes through the [`sys`] layer, which is the only place where
//! `unsafe` code is allowed.

pub mod apps;
pub mod autostart;
pub mod batch;
pub mod cleanup;
pub mod diagnostics;
pub mod environment;
pub mod error;
pub mod format;
pub mod health;
pub mod i18n;
pub mod instance;
pub mod journal;
pub mod metrics;
pub mod os;
pub mod paths;
pub mod profile_file;
pub mod profiles;
pub mod report;
pub mod restore;
pub mod settings;
pub mod startup;
pub mod sys;
pub mod tweak;
pub mod tweaks;
pub mod update;

pub use error::{CoreError, Result};

/// User-visible application name. Every place that shows the name reads it
/// from here (window title, about box, logs).
pub const APP_NAME: &str = "PwR OptiCore";

/// File-system safe variant of [`APP_NAME`], used for the data directory
/// (`%ProgramData%\PwR-OptiCore`).
pub const APP_DIR_NAME: &str = "PwR-OptiCore";

/// Application version, taken from the workspace manifest.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
