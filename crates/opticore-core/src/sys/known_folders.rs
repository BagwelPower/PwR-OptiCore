//! Known Folder resolution.

use std::path::PathBuf;

use crate::Result;

/// Returns `%ProgramData%` (normally `C:\ProgramData`).
#[cfg(windows)]
pub fn program_data() -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_ProgramData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    // SAFETY: `FOLDERID_ProgramData` is a valid static GUID, the flags are the
    // documented default and `None` selects the current user's token. On
    // success the API returns a NUL-terminated wide string allocated with
    // CoTaskMemAlloc that we own and must free exactly once.
    let pwstr = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None) }
        .map_err(|_| crate::CoreError::KnownFolder("ProgramData"))?;

    // SAFETY: `pwstr` is non-null and NUL-terminated (API contract), and it
    // stays alive until the `CoTaskMemFree` call below.
    let wide = unsafe { pwstr.as_wide() }.to_vec();

    // SAFETY: the pointer came from SHGetKnownFolderPath, has not been freed
    // yet and is not used after this call.
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };

    Ok(PathBuf::from(std::ffi::OsString::from_wide(&wide)))
}

/// Development stand-in: `$OPTICORE_DATA_DIR` or the temp directory.
#[cfg(not(windows))]
pub fn program_data() -> Result<PathBuf> {
    Ok(std::env::var_os("OPTICORE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir))
}
