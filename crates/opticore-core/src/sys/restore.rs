//! System Restore (SRSetRestorePointW) behind the [`RestoreBackend`] trait.

use serde::{Deserialize, Serialize};

/// Why a restore point could not be started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum RestoreFailure {
    /// System Protection is turned off (ERROR_SERVICE_DISABLED).
    #[error("System Restore is disabled")]
    Disabled,
    #[error("restore points cannot be created in safe mode")]
    SafeMode,
    #[error("System Restore is in standby because disk space is low")]
    DiskFull,
    #[error("timed out waiting for System Restore")]
    Timeout,
    #[error("System Restore failed: {0}")]
    Other(String),
}

pub trait RestoreBackend: Send + Sync {
    /// Starts a restore point (BEGIN_SYSTEM_CHANGE / MODIFY_SETTINGS) and
    /// returns its sequence number.
    fn begin(&self, description: &str) -> Result<i64, RestoreFailure>;
    /// Ends the change started by [`begin`](Self::begin).
    fn end(&self, sequence: i64) -> Result<(), RestoreFailure>;
    /// Cancels it (the point is removed).
    fn cancel(&self, sequence: i64) -> Result<(), RestoreFailure>;
}

#[cfg(windows)]
pub use native::NativeRestore;

#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{
        ERROR_BAD_ENVIRONMENT, ERROR_DISK_FULL, ERROR_SERVICE_DISABLED, ERROR_SUCCESS,
        ERROR_TIMEOUT, FreeLibrary, HMODULE,
    };
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::Win32::System::Restore::*;
    use windows::core::{BOOL, s, w};

    use super::*;
    use crate::sys::com::ComApartment;

    type SrSetRestorePointW =
        unsafe extern "system" fn(*const RESTOREPOINTINFOW, *mut STATEMGRSTATUS) -> BOOL;

    #[derive(Debug, Default)]
    pub struct NativeRestore;

    struct Library(HMODULE);
    impl Drop for Library {
        fn drop(&mut self) {
            // SAFETY: the module was loaded by LoadLibraryExW and no function
            // pointer obtained from it outlives this guard.
            let _ = unsafe { FreeLibrary(self.0) };
        }
    }

    /// Calls SRSetRestorePointW, loaded at run time from System32 as the
    /// documentation requires (no load-time linking).
    fn call(
        event: RESTOREPOINTINFO_EVENT_TYPE,
        kind: RESTOREPOINTINFO_TYPE,
        sequence: i64,
        description: &str,
    ) -> Result<i64, RestoreFailure> {
        let _com = ComApartment::enter().map_err(|e| RestoreFailure::Other(e.to_string()))?;
        // SAFETY: literal library name; the search is restricted to
        // System32 so a planted DLL cannot be picked up.
        let module =
            unsafe { LoadLibraryExW(w!("srclient.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                .map_err(|e| RestoreFailure::Other(format!("srclient.dll: {e}")))?;
        let lib = Library(module);
        // SAFETY: valid module handle and literal export name.
        let proc = unsafe { GetProcAddress(lib.0, s!("SRSetRestorePointW")) }
            .ok_or_else(|| RestoreFailure::Other("SRSetRestorePointW not found".into()))?;
        // SAFETY: the export has exactly this signature (srrestoreptapi.h).
        let func: SrSetRestorePointW = unsafe { std::mem::transmute(proc) };

        // Truncate to MAX_DESC_W - 1 UTF-16 units, keeping the final NUL.
        // (The struct is packed, so build the array separately.)
        let mut desc = [0u16; MAX_DESC_W as usize];
        for (dst, src) in desc
            .iter_mut()
            .zip(description.encode_utf16().take(MAX_DESC_W as usize - 1))
        {
            *dst = src;
        }
        let info = RESTOREPOINTINFOW {
            dwEventType: event,
            dwRestorePtType: kind,
            llSequenceNumber: sequence,
            szDescription: desc,
        };
        let mut status = STATEMGRSTATUS::default();
        // SAFETY: both structs are valid for the duration of the call and the
        // library stays loaded (`lib`) until we return.
        let ok = unsafe { func(&info, &mut status) }.as_bool();
        // Copy the fields out of the packed struct before comparing.
        let (code, seq) = (status.nStatus, status.llSequenceNumber);
        if ok && code == ERROR_SUCCESS {
            return Ok(seq);
        }
        Err(match code {
            ERROR_SERVICE_DISABLED => RestoreFailure::Disabled,
            ERROR_BAD_ENVIRONMENT => RestoreFailure::SafeMode,
            ERROR_DISK_FULL => RestoreFailure::DiskFull,
            ERROR_TIMEOUT => RestoreFailure::Timeout,
            other => RestoreFailure::Other(format!("status {}", other.0)),
        })
    }

    impl RestoreBackend for NativeRestore {
        fn begin(&self, description: &str) -> Result<i64, RestoreFailure> {
            call(BEGIN_SYSTEM_CHANGE, MODIFY_SETTINGS, 0, description)
        }
        fn end(&self, sequence: i64) -> Result<(), RestoreFailure> {
            call(END_SYSTEM_CHANGE, MODIFY_SETTINGS, sequence, "").map(|_| ())
        }
        fn cancel(&self, sequence: i64) -> Result<(), RestoreFailure> {
            call(END_SYSTEM_CHANGE, CANCELLED_OPERATION, sequence, "").map(|_| ())
        }
    }
}
