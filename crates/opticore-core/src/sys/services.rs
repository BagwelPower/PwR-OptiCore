//! Windows service configuration behind the [`ServiceBackend`] trait.

use serde::{Deserialize, Serialize};

use super::error::SysResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartType {
    /// Driver start types; recorded so they can be restored, never set by tweaks.
    Boot,
    System,
    Automatic,
    Manual,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceConfig {
    pub start_type: StartType,
    /// "Automatic (Delayed Start)". Only meaningful with `Automatic`.
    pub delayed_auto_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Stopped,
    Running,
    /// Starting, stopping, paused...
    Transitioning,
}

pub trait ServiceBackend: Send + Sync {
    /// `Ok(None)` if the service is not installed.
    fn config(&self, name: &str) -> SysResult<Option<ServiceConfig>>;
    fn set_config(&self, name: &str, config: &ServiceConfig) -> SysResult<()>;
    fn state(&self, name: &str) -> SysResult<ServiceState>;
    /// Requests a stop and waits (bounded) until the service has stopped.
    fn stop(&self, name: &str) -> SysResult<()>;
    /// Starts the service (does not wait for it to be fully running).
    fn start(&self, name: &str) -> SysResult<()>;
    /// Number of running Win32 services (drivers excluded).
    fn running_count(&self) -> SysResult<usize>;
}

#[cfg(windows)]
pub use native::NativeServices;

#[cfg(windows)]
mod native {
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::System::Services::*;
    use windows::core::{HSTRING, Owned, PCWSTR};

    use super::*;
    use crate::sys::error::SysError;

    const STOP_TIMEOUT: Duration = Duration::from_secs(20);

    #[derive(Debug, Default)]
    pub struct NativeServices;

    fn open_manager() -> SysResult<Owned<SC_HANDLE>> {
        // SAFETY: null machine/database names select the local SCM; the
        // returned handle is wrapped in `Owned`, which closes it once.
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map(|h| unsafe { Owned::new(h) })
            .map_err(|e| SysError::from_win("open service manager", "SCM", &e))
    }

    fn open_service(name: &str, access: u32) -> SysResult<Owned<SC_HANDLE>> {
        let scm = open_manager()?;
        let wname = HSTRING::from(name);
        // SAFETY: `scm` is a valid SCM handle for the duration of the call,
        // `wname` is NUL-terminated; ownership of the result goes to `Owned`.
        unsafe { OpenServiceW(*scm, &wname, access) }
            .map(|h| unsafe { Owned::new(h) })
            .map_err(|e| SysError::from_win("open service", name, &e))
    }

    fn start_type_from(raw: SERVICE_START_TYPE) -> SysResult<StartType> {
        Ok(match raw {
            SERVICE_BOOT_START => StartType::Boot,
            SERVICE_SYSTEM_START => StartType::System,
            SERVICE_AUTO_START => StartType::Automatic,
            SERVICE_DEMAND_START => StartType::Manual,
            SERVICE_DISABLED => StartType::Disabled,
            other => {
                return Err(SysError::InvalidData {
                    target: "service start type".into(),
                    message: format!("unknown value {}", other.0),
                });
            }
        })
    }

    fn start_type_to(t: StartType) -> SERVICE_START_TYPE {
        match t {
            StartType::Boot => SERVICE_BOOT_START,
            StartType::System => SERVICE_SYSTEM_START,
            StartType::Automatic => SERVICE_AUTO_START,
            StartType::Manual => SERVICE_DEMAND_START,
            StartType::Disabled => SERVICE_DISABLED,
        }
    }

    fn query_status(h: SC_HANDLE, name: &str) -> SysResult<SERVICE_STATUS> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: `h` is a valid handle opened with SERVICE_QUERY_STATUS and
        // `status` is a properly sized, writable SERVICE_STATUS.
        unsafe { QueryServiceStatus(h, &mut status) }
            .map_err(|e| SysError::from_win("query service status", name, &e))?;
        Ok(status)
    }

    impl ServiceBackend for NativeServices {
        fn config(&self, name: &str) -> SysResult<Option<ServiceConfig>> {
            let h = match open_service(name, SERVICE_QUERY_CONFIG) {
                Ok(h) => h,
                Err(SysError::NotFound { .. }) => return Ok(None),
                Err(e) => return Err(e),
            };

            // First call asks for the required buffer size.
            let mut needed = 0u32;
            // SAFETY: a null buffer with size 0 is the documented way to
            // query the required size; `needed` is a valid out pointer.
            let first = unsafe { QueryServiceConfigW(*h, None, 0, &mut needed) };
            if let Err(e) = first
                && e.code() != SysError::hresult_of(ERROR_INSUFFICIENT_BUFFER.0)
            {
                return Err(SysError::from_win("query service config", name, &e));
            }
            // u64 elements keep the buffer suitably aligned for the struct.
            let mut buf = vec![0u64; (needed as usize).div_ceil(8).max(1)];
            let cfg_ptr = buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
            // SAFETY: `buf` is at least `needed` bytes, 8-byte aligned and
            // outlives the call; the API writes the struct and its strings
            // into it.
            unsafe { QueryServiceConfigW(*h, Some(cfg_ptr), (buf.len() * 8) as u32, &mut needed) }
                .map_err(|e| SysError::from_win("query service config", name, &e))?;
            // SAFETY: the call above succeeded, so the buffer starts with an
            // initialised QUERY_SERVICE_CONFIGW.
            let raw_start = unsafe { (*cfg_ptr).dwStartType };
            let start_type = start_type_from(raw_start)?;

            let mut info = [0u8; std::mem::size_of::<SERVICE_DELAYED_AUTO_START_INFO>()];
            let mut needed2 = 0u32;
            // SAFETY: `info` is exactly the size of the requested structure.
            let delayed = unsafe {
                QueryServiceConfig2W(
                    *h,
                    SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                    Some(&mut info),
                    &mut needed2,
                )
            }
            .map(|()| {
                // SAFETY: the API filled `info` with a
                // SERVICE_DELAYED_AUTO_START_INFO; read_unaligned copes with
                // the byte array's alignment.
                let v = unsafe {
                    std::ptr::read_unaligned(
                        info.as_ptr().cast::<SERVICE_DELAYED_AUTO_START_INFO>(),
                    )
                };
                v.fDelayedAutostart.as_bool()
            })
            .unwrap_or(false);

            Ok(Some(ServiceConfig {
                start_type,
                delayed_auto_start: delayed && start_type == StartType::Automatic,
            }))
        }

        fn set_config(&self, name: &str, config: &ServiceConfig) -> SysResult<()> {
            let h = open_service(name, SERVICE_CHANGE_CONFIG | SERVICE_QUERY_CONFIG)?;
            // SAFETY: valid handle with SERVICE_CHANGE_CONFIG; every optional
            // pointer is null, meaning "leave unchanged".
            unsafe {
                ChangeServiceConfigW(
                    *h,
                    ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                    start_type_to(config.start_type),
                    SERVICE_ERROR(SERVICE_NO_CHANGE),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    None,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                )
            }
            .map_err(|e| SysError::from_win("change service config", name, &e))?;

            if config.start_type == StartType::Automatic {
                let info = SERVICE_DELAYED_AUTO_START_INFO {
                    fDelayedAutostart: config.delayed_auto_start.into(),
                };
                // SAFETY: `info` lives across the call and matches the
                // requested info level.
                unsafe {
                    ChangeServiceConfig2W(
                        *h,
                        SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                        Some(std::ptr::from_ref(&info).cast()),
                    )
                }
                .map_err(|e| SysError::from_win("change delayed start", name, &e))?;
            }
            tracing::info!(service = name, ?config, "service configuration changed");
            Ok(())
        }

        fn state(&self, name: &str) -> SysResult<ServiceState> {
            let h = open_service(name, SERVICE_QUERY_STATUS)?;
            Ok(match query_status(*h, name)?.dwCurrentState {
                SERVICE_STOPPED => ServiceState::Stopped,
                SERVICE_RUNNING => ServiceState::Running,
                _ => ServiceState::Transitioning,
            })
        }

        fn stop(&self, name: &str) -> SysResult<()> {
            let h = open_service(name, SERVICE_STOP | SERVICE_QUERY_STATUS)?;
            if query_status(*h, name)?.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            let mut status = SERVICE_STATUS::default();
            // SAFETY: valid handle with SERVICE_STOP; `status` is writable.
            unsafe { ControlService(*h, SERVICE_CONTROL_STOP, &mut status) }
                .map_err(|e| SysError::from_win("stop service", name, &e))?;
            let deadline = Instant::now() + STOP_TIMEOUT;
            while query_status(*h, name)?.dwCurrentState != SERVICE_STOPPED {
                if Instant::now() > deadline {
                    return Err(SysError::Os {
                        op: "stop service",
                        target: name.into(),
                        code: 1053, // ERROR_SERVICE_REQUEST_TIMEOUT
                        message: "the service did not stop in time".into(),
                    });
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            tracing::info!(service = name, "service stopped");
            Ok(())
        }

        fn start(&self, name: &str) -> SysResult<()> {
            let h = open_service(name, SERVICE_START | SERVICE_QUERY_STATUS)?;
            if query_status(*h, name)?.dwCurrentState == SERVICE_RUNNING {
                return Ok(());
            }
            // SAFETY: valid handle with SERVICE_START; no arguments.
            unsafe { StartServiceW(*h, None) }
                .map_err(|e| SysError::from_win("start service", name, &e))?;
            tracing::info!(service = name, "service started");
            Ok(())
        }

        fn running_count(&self) -> SysResult<usize> {
            let scm = {
                // SAFETY: as in `open_manager`, with enumeration rights.
                let h = unsafe {
                    OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE)
                }
                .map_err(|e| SysError::from_win("open service manager", "SCM", &e))?;
                // SAFETY: freshly opened handle, closed once by `Owned`.
                unsafe { Owned::new(h) }
            };
            let mut total = 0usize;
            let mut resume = 0u32;
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let mut needed = 0u32;
                let mut returned = 0u32;
                // SAFETY: `buf`, `needed`, `returned` and `resume` are valid
                // for the call; the buffer content is not interpreted, only
                // the number of entries is used.
                let r = unsafe {
                    EnumServicesStatusExW(
                        *scm,
                        SC_ENUM_PROCESS_INFO,
                        SERVICE_WIN32,
                        SERVICE_ACTIVE,
                        Some(&mut buf),
                        &mut needed,
                        &mut returned,
                        Some(&mut resume),
                        PCWSTR::null(),
                    )
                };
                total += returned as usize;
                match r {
                    Ok(()) => return Ok(total),
                    Err(e)
                        if e.code()
                            == SysError::hresult_of(
                                windows::Win32::Foundation::ERROR_MORE_DATA.0,
                            ) =>
                    {
                        if returned == 0 {
                            buf.resize((needed as usize).max(buf.len() * 2), 0);
                        }
                    }
                    Err(e) => return Err(SysError::from_win("enumerate services", "SCM", &e)),
                }
            }
        }
    }
}
