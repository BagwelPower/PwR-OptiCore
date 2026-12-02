//! Single-instance guard.
//!
//! Two copies of the app could otherwise apply and undo changes through the
//! same journal at the same time. An exclusive lock on a file in the data
//! directory (released automatically when the process exits, even after a
//! crash) prevents that.

use std::fs::{File, OpenOptions};
use std::path::Path;

/// Holds the lock for as long as it lives.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error("another instance is already running")]
    AlreadyRunning,
    #[error("cannot create the lock file: {0}")]
    Io(#[from] std::io::Error),
}

impl InstanceLock {
    pub fn acquire(path: &Path) -> Result<Self, LockError> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => Err(LockError::AlreadyRunning),
            Err(std::fs::TryLockError::Error(e)) => Err(LockError::Io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_fails_until_first_is_dropped() {
        let p = std::env::temp_dir().join(format!("opticore-lock-{}", std::process::id()));
        let a = InstanceLock::acquire(&p).unwrap();
        assert!(matches!(
            InstanceLock::acquire(&p),
            Err(LockError::AlreadyRunning)
        ));
        drop(a);
        assert!(InstanceLock::acquire(&p).is_ok());
        let _ = std::fs::remove_file(&p);
    }
}
