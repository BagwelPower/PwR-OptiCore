//! Scheduled tasks behind the [`TaskBackend`] trait.

use super::error::SysResult;

/// What starts a scheduled task (simplified).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    Boot,
    Logon,
    /// Once, daily, weekly or monthly.
    Schedule,
    Idle,
    Event,
    Other,
}

/// A registered task as listed for the startup manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskInfo {
    /// Full path, e.g. `\GoogleUpdateTaskMachineCore`.
    pub path: String,
    pub enabled: bool,
    /// Program of the first "start a program" action, as written in the task.
    pub program: Option<String>,
    pub triggers: Vec<TriggerKind>,
}

pub trait TaskBackend: Send + Sync {
    /// Every task outside the `\Microsoft` folder tree (Windows' own tasks).
    fn list_third_party(&self) -> SysResult<Vec<TaskInfo>> {
        Ok(Vec::new())
    }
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
        IExecAction, IRegisteredTask, ITaskFolder, ITaskService, TASK_ACTION_EXEC,
        TASK_ACTION_TYPE, TASK_CREATE, TASK_ENUM_HIDDEN, TASK_LOGON_INTERACTIVE_TOKEN,
        TASK_TRIGGER_BOOT, TASK_TRIGGER_DAILY, TASK_TRIGGER_EVENT, TASK_TRIGGER_IDLE,
        TASK_TRIGGER_LOGON, TASK_TRIGGER_MONTHLY, TASK_TRIGGER_TIME, TASK_TRIGGER_TYPE2,
        TASK_TRIGGER_WEEKLY, TaskScheduler,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::BSTR;
    use windows::core::Interface;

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

    /// Reads one task; errors on a single task are logged and skipped.
    fn describe(task: &IRegisteredTask) -> windows::core::Result<TaskInfo> {
        // SAFETY (whole function): `task` is a valid IRegisteredTask; every
        // out pointer is a local that outlives its call; collection indices
        // are 1-based and within Count.
        unsafe {
            let path = task.Path()?.display().to_string();
            let enabled = task.Enabled()?.0 != 0;
            let def = task.Definition()?;
            let mut program = None;
            let actions = def.Actions()?;
            let mut n = 0i32;
            actions.Count(&mut n)?;
            for i in 1..=n {
                let a = actions.get_Item(i)?;
                let mut t = TASK_ACTION_TYPE::default();
                a.Type(&mut t)?;
                if t == TASK_ACTION_EXEC {
                    let exec: IExecAction = a.cast()?;
                    let mut p = BSTR::new();
                    exec.Path(&mut p)?;
                    program = Some(p.display().to_string());
                    break;
                }
            }
            let mut triggers = Vec::new();
            let coll = def.Triggers()?;
            let mut m = 0i32;
            coll.Count(&mut m)?;
            for i in 1..=m {
                let t = coll.get_Item(i)?;
                let mut kind = TASK_TRIGGER_TYPE2::default();
                t.Type(&mut kind)?;
                let k = match kind {
                    TASK_TRIGGER_BOOT => TriggerKind::Boot,
                    TASK_TRIGGER_LOGON => TriggerKind::Logon,
                    TASK_TRIGGER_TIME | TASK_TRIGGER_DAILY | TASK_TRIGGER_WEEKLY
                    | TASK_TRIGGER_MONTHLY => TriggerKind::Schedule,
                    TASK_TRIGGER_IDLE => TriggerKind::Idle,
                    TASK_TRIGGER_EVENT => TriggerKind::Event,
                    _ => TriggerKind::Other,
                };
                if !triggers.contains(&k) {
                    triggers.push(k);
                }
            }
            Ok(TaskInfo {
                path,
                enabled,
                program,
                triggers,
            })
        }
    }

    fn walk(
        folder: &ITaskFolder,
        out: &mut Vec<TaskInfo>,
        depth: u32,
    ) -> windows::core::Result<()> {
        if depth > 16 {
            return Ok(());
        }
        // SAFETY: valid folder; indices are 1-based VARIANTs within Count.
        unsafe {
            let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
            for i in 1..=tasks.Count()? {
                let t = tasks.get_Item(&VARIANT::from(i))?;
                match describe(&t) {
                    Ok(info) => out.push(info),
                    Err(e) => tracing::warn!(error = %e, "cannot read a scheduled task"),
                }
            }
            let subs = folder.GetFolders(0)?;
            for i in 1..=subs.Count()? {
                let f = subs.get_Item(&VARIANT::from(i))?;
                let path = f.Path()?.display().to_string();
                if path.eq_ignore_ascii_case("\\Microsoft") {
                    continue; // Windows' own tasks
                }
                if let Err(e) = walk(&f, out, depth + 1) {
                    tracing::warn!(folder = %path, error = %e, "cannot read a task folder");
                }
            }
        }
        Ok(())
    }

    impl TaskBackend for NativeTasks {
        fn list_third_party(&self) -> SysResult<Vec<TaskInfo>> {
            let _com = ComApartment::enter()?;
            let root = root_folder("\\")?;
            let mut out = Vec::new();
            walk(&root, &mut out, 0).map_err(|e| SysError::from_win("list tasks", "\\", &e))?;
            Ok(out)
        }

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
