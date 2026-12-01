//! Scheduled tasks behind the [`TaskBackend`] trait.

use super::error::SysResult;

pub trait TaskBackend: Send + Sync {
    /// `Ok(None)` if the task does not exist. Paths are full Task Scheduler
    /// paths such as `\Microsoft\Windows\Autochk\Proxy`.
    fn is_enabled(&self, path: &str) -> SysResult<Option<bool>>;
    fn set_enabled(&self, path: &str, enabled: bool) -> SysResult<()>;
}

#[cfg(windows)]
pub use native::NativeTasks;

#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::TaskScheduler::{IRegisteredTask, ITaskService, TaskScheduler};
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::BSTR;

    use super::*;
    use crate::sys::com::ComApartment;
    use crate::sys::error::SysError;

    #[derive(Debug, Default)]
    pub struct NativeTasks;

    fn with_task<T>(
        path: &str,
        f: impl FnOnce(&IRegisteredTask) -> SysResult<T>,
    ) -> SysResult<Option<T>> {
        let _com = ComApartment::enter()?;
        let err = |op, e: &windows::core::Error| SysError::from_win(op, path, e);
        // SAFETY: COM is initialised on this thread (`_com`); the class and
        // interface come from the Task Scheduler type library.
        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| err("create task service", &e))?;
        let empty = VARIANT::default();
        // SAFETY: empty VARIANTs mean local machine / current user.
        unsafe { service.Connect(&empty, &empty, &empty, &empty) }
            .map_err(|e| err("connect task service", &e))?;
        // SAFETY: valid connected service; BSTRs live across the calls.
        let root = unsafe { service.GetFolder(&BSTR::from("\\")) }
            .map_err(|e| err("open task folder", &e))?;
        let task = match unsafe { root.GetTask(&BSTR::from(path)) } {
            Ok(t) => t,
            Err(e) => {
                return match SysError::from_win("open task", path, &e) {
                    SysError::NotFound { .. } => Ok(None),
                    other => Err(other),
                };
            }
        };
        f(&task).map(Some)
    }

    impl TaskBackend for NativeTasks {
        fn is_enabled(&self, path: &str) -> SysResult<Option<bool>> {
            with_task(path, |task| {
                // SAFETY: `task` is a valid IRegisteredTask.
                unsafe { task.Enabled() }
                    .map(|v| v.0 != 0)
                    .map_err(|e| SysError::from_win("read task state", path, &e))
            })
        }

        fn set_enabled(&self, path: &str, enabled: bool) -> SysResult<()> {
            with_task(path, |task| {
                let v = if enabled { VARIANT_TRUE } else { VARIANT_FALSE };
                // SAFETY: `task` is a valid IRegisteredTask.
                unsafe { task.SetEnabled(v) }
                    .map_err(|e| SysError::from_win("change task state", path, &e))
            })?
            .ok_or_else(|| SysError::NotFound {
                target: path.into(),
            })?;
            tracing::info!(task = path, enabled, "scheduled task changed");
            Ok(())
        }
    }
}
