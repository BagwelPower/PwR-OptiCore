//! Native Open/Save file dialogs (IFileOpenDialog / IFileSaveDialog).
//!
//! Must be called on the UI thread (a single-threaded COM apartment, which
//! winit sets up). The call blocks until the user closes the dialog.

use std::path::PathBuf;

/// A file type filter, e.g. ("PwR OptiCore profile", "*.opticore.json").
pub struct Filter<'a> {
    pub name: &'a str,
    pub pattern: &'a str,
}

#[cfg(windows)]
mod native {
    use std::path::PathBuf;

    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileOpenDialog,
        FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, PCWSTR};

    use super::Filter;

    pub fn show(save: bool, filter: &Filter<'_>, default_name: Option<&str>) -> Option<PathBuf> {
        let _com = match crate::sys::com::ComApartment::enter_sta() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(error = %e, "file dialog needs a single-threaded apartment");
                return None;
            }
        };
        let clsid = if save { FileSaveDialog } else { FileOpenDialog };
        // SAFETY: called on the UI thread, which is an initialised STA; the
        // CLSIDs and interface are from the shell type library.
        let dialog: IFileDialog =
            unsafe { CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let name = HSTRING::from(filter.name);
        let pattern = HSTRING::from(filter.pattern);
        let spec = [COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        }];
        // SAFETY: `spec` and the HSTRINGs it points to live until the dialog
        // is closed below; all other arguments are owned values.
        unsafe {
            dialog.SetFileTypes(&spec).ok()?;
            let options = dialog.GetOptions().ok()?;
            let extra = if save {
                FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM
            } else {
                FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM
            };
            dialog.SetOptions(options | extra).ok()?;
            if let Some(n) = default_name {
                dialog.SetFileName(&HSTRING::from(n)).ok()?;
            }
            // Cancel is reported as an error: no file chosen.
            dialog.Show(None).ok()?;
            let item = dialog.GetResult().ok()?;
            let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = path.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const _));
            s.map(PathBuf::from)
        }
    }
}

/// Asks where to save a file. `None` if cancelled.
pub fn save_file(filter: &Filter<'_>, default_name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        native::show(true, filter, Some(default_name))
    }
    #[cfg(not(windows))]
    {
        // Development stand-in: a fixed file in the data directory.
        let _ = filter;
        crate::sys::known_folders::program_data()
            .ok()
            .map(|d| d.join(default_name))
    }
}

/// Asks for a file to open. `None` if cancelled.
pub fn open_file(filter: &Filter<'_>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        native::show(false, filter, None)
    }
    #[cfg(not(windows))]
    {
        let _ = filter;
        std::env::var_os("OPTICORE_DEMO_OPEN").map(PathBuf::from)
    }
}
