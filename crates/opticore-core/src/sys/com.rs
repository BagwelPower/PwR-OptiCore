//! COM initialisation helpers.

#[cfg(windows)]
pub(crate) use native::ComApartment;
#[cfg(windows)]
pub use native::init_process_security;

/// Non-Windows stand-in.
#[cfg(not(windows))]
pub fn init_process_security() -> super::error::SysResult<()> {
    Ok(())
}

#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{HLOCAL, LocalFree, RPC_E_CHANGED_MODE};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::PSECURITY_DESCRIPTOR;
    use windows::Win32::System::Com::{
        COINIT_MULTITHREADED, CoInitializeEx, CoInitializeSecurity, CoUninitialize, EOAC_NONE,
        RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IDENTIFY,
    };
    use windows::core::w;

    use crate::sys::error::{SysError, SysResult};

    /// Keeps COM initialised on the current thread for its lifetime.
    pub(crate) struct ComApartment {
        initialized: bool,
    }

    impl ComApartment {
        /// Single-threaded apartment, as UI objects such as the file dialogs
        /// require. On the UI thread COM is normally already an STA (then
        /// this is a counted no-op).
        pub(crate) fn enter_sta() -> SysResult<Self> {
            use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
            // SAFETY: balanced by CoUninitialize in Drop when it succeeded.
            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            if hr.is_ok() {
                Ok(Self { initialized: true })
            } else {
                Err(SysError::from_win(
                    "initialise COM (STA)",
                    "thread",
                    &hr.into(),
                ))
            }
        }

        pub(crate) fn enter() -> SysResult<Self> {
            // SAFETY: no reserved pointer; balanced by CoUninitialize in Drop
            // only when this call succeeded.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() {
                Ok(Self { initialized: true })
            } else if hr == RPC_E_CHANGED_MODE {
                // The thread is already an STA (e.g. the UI thread): COM is
                // usable, but we must not uninitialise it.
                Ok(Self { initialized: false })
            } else {
                Err(SysError::from_win("initialise COM", "thread", &hr.into()))
            }
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.initialized {
                // SAFETY: matches the successful CoInitializeEx in `enter`.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// Process-wide COM security. System Restore requires that
    /// NetworkService, LocalService and System can call back into the
    /// process (SRSetRestorePointW documentation).
    ///
    /// CoInitializeSecurity must run once, before any COM marshalling, and
    /// its settings only last while COM stays initialised in the process.
    /// So a dedicated thread joins the MTA, sets the security and then parks
    /// for the life of the process. The UI thread is left alone, so winit
    /// can still make it an OLE single-threaded apartment.
    pub fn init_process_security() -> SysResult<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("com-keeper".into())
            .spawn(move || {
                let apartment = ComApartment::enter();
                let result = apartment
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|_| set_security());
                let ok = result.is_ok();
                let _ = tx.send(result);
                if ok {
                    // Keep the MTA (and with it the security settings) alive.
                    loop {
                        std::thread::park();
                    }
                }
            })
            .map_err(|e| SysError::Os {
                op: "spawn thread",
                target: "com-keeper".into(),
                code: -1,
                message: e.to_string(),
            })?;
        rx.recv().map_err(|e| SysError::Os {
            op: "initialise COM security",
            target: "process".into(),
            code: -1,
            message: e.to_string(),
        })?
    }

    fn set_security() -> SysResult<()> {
        // COM_RIGHTS_EXECUTE | COM_RIGHTS_EXECUTE_LOCAL (0x3) for SYSTEM,
        // Administrators, NetworkService and LocalService.
        let sddl = w!("O:BAG:BAD:(A;;0x3;;;SY)(A;;0x3;;;BA)(A;;0x3;;;NS)(A;;0x3;;;LS)");
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `sddl` is a static NUL-terminated string; on success `sd`
        // receives a LocalAlloc'ed descriptor freed below.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl,
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .map_err(|e| SysError::from_win("build COM security descriptor", "process", &e))?;
        // SAFETY: `sd` is a valid self-relative descriptor for the duration
        // of the call; all other pointers are optional and null.
        let result = unsafe {
            CoInitializeSecurity(
                Some(sd),
                -1,
                None,
                None,
                RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
                RPC_C_IMP_LEVEL_IDENTIFY,
                None,
                EOAC_NONE,
                None,
            )
        };
        // SAFETY: `sd.0` was allocated by
        // ConvertStringSecurityDescriptorToSecurityDescriptorW with LocalAlloc.
        unsafe { LocalFree(Some(HLOCAL(sd.0))) };
        result.map_err(|e| SysError::from_win("initialise COM security", "process", &e))
    }
}
