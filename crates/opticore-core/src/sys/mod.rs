//! Thin wrappers around operating-system APIs.
//!
//! This is the only module where `unsafe` is permitted. Every `unsafe` block
//! carries a `SAFETY:` comment explaining why it is sound.
//!
//! On non-Windows hosts the functions fall back to harmless stand-ins so the
//! core crate can be built and unit-tested on any developer machine.
#![allow(unsafe_code)]

pub mod dialog;
pub mod known_folders;
pub mod locale;
