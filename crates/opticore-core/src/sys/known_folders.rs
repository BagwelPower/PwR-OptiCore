//! Known Folder resolution (`SHGetKnownFolderPath`).
//!
//! Known Folders are used instead of environment variables because the app
//! runs elevated and must not trust paths a standard user can redirect
//! through their own environment.

use std::path::PathBuf;

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownFolder {
    /// `C:\ProgramData`
    ProgramData,
    /// `C:\Windows`
    Windows,
    /// `%USERPROFILE%`
    Profile,
    /// `%LOCALAPPDATA%`
    LocalAppData,
    /// The user's Startup folder.
    Startup,
    /// The all-users Startup folder.
    CommonStartup,
    /// `C:\Program Files` (64-bit).
    ProgramFiles,
}

impl KnownFolder {
    fn label(self) -> &'static str {
        match self {
            KnownFolder::ProgramData => "ProgramData",
            KnownFolder::Windows => "Windows",
            KnownFolder::Profile => "Profile",
            KnownFolder::LocalAppData => "LocalAppData",
            KnownFolder::Startup => "Startup",
            KnownFolder::CommonStartup => "CommonStartup",
            KnownFolder::ProgramFiles => "ProgramFiles",
        }
    }
}

#[cfg(windows)]
impl KnownFolder {
    /// Folders that belong to a user (resolved for the signed-in user when
    /// the app runs as a different administrator).
    fn per_user(self) -> bool {
        matches!(
            self,
            KnownFolder::Profile | KnownFolder::LocalAppData | KnownFolder::Startup
        )
    }
}

/// Raw token handle of the signed-in user, set by `session::detect_other_user`
/// and kept open for the life of the process.
#[cfg(windows)]
static USER_TOKEN: std::sync::OnceLock<isize> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(crate) fn set_user_token(token: super::session::native::Token) {
    let raw = token.0.0 as isize;
    if USER_TOKEN.set(raw).is_ok() {
        // Intentionally leaked: needed until the process exits.
        std::mem::forget(token);
    }
}

#[cfg(windows)]
pub fn get(folder: KnownFolder) -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::*;

    let id = match folder {
        KnownFolder::ProgramData => FOLDERID_ProgramData,
        KnownFolder::Windows => FOLDERID_Windows,
        KnownFolder::Profile => FOLDERID_Profile,
        KnownFolder::LocalAppData => FOLDERID_LocalAppData,
        KnownFolder::Startup => FOLDERID_Startup,
        KnownFolder::CommonStartup => FOLDERID_CommonStartup,
        KnownFolder::ProgramFiles => FOLDERID_ProgramFiles,
    };
    let token = USER_TOKEN
        .get()
        .filter(|_| folder.per_user())
        .map(|raw| windows::Win32::Foundation::HANDLE(*raw as *mut core::ffi::c_void));
    // SAFETY: `id` is a valid GUID and the flags are the documented default.
    // `token` is either None (current user) or the signed-in user's token,
    // opened with TOKEN_QUERY | TOKEN_IMPERSONATE as the API requires and
    // kept open for the process lifetime. On success the API returns a
    // NUL-terminated wide string allocated with CoTaskMemAlloc that we own
    // and must free exactly once.
    let pwstr = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, token) }
        .map_err(|_| crate::CoreError::KnownFolder(folder.label()))?;
    // SAFETY: `pwstr` is non-null and NUL-terminated (API contract), and it
    // stays alive until the `CoTaskMemFree` call below.
    let wide = unsafe { pwstr.as_wide() }.to_vec();
    // SAFETY: the pointer came from SHGetKnownFolderPath, has not been freed
    // yet and is not used after this call.
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&wide)))
}

/// Development stand-in, rooted at `$OPTICORE_DATA_DIR` (or the temp dir).
#[cfg(not(windows))]
pub fn get(folder: KnownFolder) -> Result<PathBuf> {
    let base = std::env::var_os("OPTICORE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    Ok(match folder {
        KnownFolder::ProgramData => base,
        other => base.join("fake-windows").join(other.label()),
    })
}

/// `%ProgramData%` (normally `C:\ProgramData`).
pub fn program_data() -> Result<PathBuf> {
    get(KnownFolder::ProgramData)
}
