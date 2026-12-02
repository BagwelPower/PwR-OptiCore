//! Scheduled tasks behind the [`TaskBackend`] trait.

use super::error::SysResult;

pub trait TaskBackend: Send + Sync {
    /// `Ok(None)` if the task does not exist. Paths are full Task Scheduler
    /// paths such as `\Microsoft\Windows\Autochk\Proxy`.
    fn is_enabled(&self, path: &str) -> SysResult<Option<bool>>;
    fn set_enabled(&self, path: &str, enabled: bool) -> SysResult<()>;
    /// Registers a new task in the root folder from Task Scheduler XML.
    /// Fails if a task with that name exists.
    fn register_xml(&self, name: &str, xml: &str) -> SysResult<()>;
    /// Deletes a task from the root folder (missing is not an error).
    fn delete(&self, name: &str) -> SysResult<()>;
}

#[cfg(windows)]
pub use native::NativeTasks;

#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::TaskScheduler::{
        IRegisteredTask, ITaskFolder, ITaskService, TASK_CREATE, TASK_LOGON_INTERACTIVE_TOKEN,
        TaskScheduler,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::BSTR;

    use super::*;
    use crate::sys::com::ComApartment;
    use crate::sys::error::SysError;

    #[derive(Debug, Default)]
    pub struct NativeTasks;

    /// Root task folder of a connected Task Scheduler service. COM must be
    /// initialised on the calling thread.
    fn root_folder(path: &str) -> SysResult<ITaskFolder> {
        let err = |op, e: &windows::core::Error| SysError::from_win(op, path, e);
        // SAFETY: COM is initialised on this thread (caller); the class and
        // interface come from the Task Scheduler type library.
        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| err("create task service", &e))?;
        let empty = VARIANT::default();
        // SAFETY: empty VARIANTs mean local machine / current user.
        unsafe { service.Connect(&empty, &empty, &empty, &empty) }
            .map_err(|e| err("connect task service", &e))?;
        // SAFETY: valid connected service; the BSTR lives across the call.
        unsafe { service.GetFolder(&BSTR::from("\\")) }.map_err(|e| err("open task folder", &e))
    }

    fn with_task<T>(
        path: &str,
        f: impl FnOnce(&IRegisteredTask) -> SysResult<T>,
    ) -> SysResult<Option<T>> {
        let _com = ComApartment::enter()?;
        let root = root_folder(path)?;
        // SAFETY: valid folder; the BSTR lives across the call.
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

        fn register_xml(&self, name: &str, xml: &str) -> SysResult<()> {
            let _com = ComApartment::enter()?;
            let root = root_folder(name)?;
            let empty = VARIANT::default();
            // SAFETY: valid folder; BSTRs and VARIANTs live across the call.
            // Empty user/password with an interactive-token logon: the task
            // runs as the user named in the XML principal while signed in.
            unsafe {
                root.RegisterTask(
                    &BSTR::from(name),
                    &BSTR::from(xml),
                    TASK_CREATE.0,
                    &empty,
                    &empty,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &empty,
                )
            }
            .map_err(|e| SysError::from_win("register task", name, &e))?;
            tracing::info!(task = name, "scheduled task registered");
            Ok(())
        }

        fn delete(&self, name: &str) -> SysResult<()> {
            let _com = ComApartment::enter()?;
            let root = root_folder(name)?;
            // SAFETY: valid folder; the BSTR lives across the call.
            match unsafe { root.DeleteTask(&BSTR::from(name), 0) } {
                Ok(()) => {
                    tracing::info!(task = name, "scheduled task deleted");
                    Ok(())
                }
                Err(e) => match SysError::from_win("delete task", name, &e) {
                    SysError::NotFound { .. } => Ok(()),
                    other => Err(other),
                },
            }
        }
    }
}
