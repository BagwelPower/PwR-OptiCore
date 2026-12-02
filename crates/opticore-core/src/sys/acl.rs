//! Hardening of the application's data directory.
//!
//! The app runs elevated and later reads the journal back to write registry
//! values, services and tasks. If a standard user could edit those files,
//! they could make the elevated app write anything they like. So the data
//! directory is owned by Administrators and only SYSTEM and Administrators
//! may write; Users may only read.

use std::path::Path;

use super::error::{SysError, SysResult};

/// Owner = Administrators; protected DACL (no inheritance from
/// %ProgramData%): SYSTEM and Administrators full control, Users read &
/// execute; inherited by sub-folders and files.
#[cfg_attr(not(windows), allow(dead_code))]
const DATA_DIR_SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// Refuses directories that are symlinks/junctions (an attacker could
/// pre-create the folder as a junction to redirect our writes).
pub fn ensure_not_reparse_point(path: &Path) -> SysResult<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(SysError::from_io("inspect", path.display().to_string(), &e)),
    };
    #[cfg(windows)]
    let is_reparse = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let is_reparse = meta.file_type().is_symlink();
    if is_reparse {
        return Err(SysError::InvalidData {
            target: path.display().to_string(),
            message: "is a symbolic link or junction; refusing to use it".into(),
        });
    }
    Ok(())
}

/// Applies the owner and DACL above to `path` (and propagates the
/// inheritable entries to everything below it).
#[cfg(windows)]
pub fn secure_data_dir(path: &Path) -> SysResult<()> {
    use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
        SetNamedSecurityInfoW,
    };
    use windows::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        PSID,
    };
    use windows::core::{BOOL, HSTRING};

    ensure_not_reparse_point(path)?;
    let target = path.display().to_string();
    let sddl = HSTRING::from(DATA_DIR_SDDL);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sddl` is NUL-terminated; `sd` receives a LocalAlloc'ed
    // descriptor that is freed at the end of this function.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)
    }
    .map_err(|e| SysError::from_win("build security descriptor", &target, &e))?;

    let result = (|| {
        let mut owner = PSID::default();
        let mut defaulted = BOOL::default();
        // SAFETY: `sd` is a valid descriptor; out pointers are valid.
        unsafe { GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted) }
            .map_err(|e| SysError::from_win("read owner", &target, &e))?;
        let mut present = BOOL::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        // SAFETY: as above.
        unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) }
            .map_err(|e| SysError::from_win("read DACL", &target, &e))?;

        let wpath = HSTRING::from(path.as_os_str());
        // SAFETY: owner and DACL point into `sd`, which is alive; the path
        // is NUL-terminated. Setting the owner to Administrators is allowed
        // for an elevated administrator.
        let rc = unsafe {
            SetNamedSecurityInfoW(
                &wpath,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION
                    | DACL_SECURITY_INFORMATION
                    | PROTECTED_DACL_SECURITY_INFORMATION,
                Some(owner),
                None,
                Some(dacl),
                None,
            )
        };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(SysError::from_win32("set security", &target, rc.0))
        }
    })();
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    if result.is_ok() {
        tracing::info!(path = %path.display(), "data directory secured");
    }
    result
}

/// Whether `path` is owned by Administrators or SYSTEM — i.e. it was created
/// by an elevated process, not planted by a standard user. Errors count as
/// "not trusted".
#[cfg(windows)]
pub fn owned_by_admins(path: &Path) -> bool {
    use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows::Win32::Security::{
        IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        WinBuiltinAdministratorsSid, WinLocalSystemSid,
    };
    use windows::core::HSTRING;

    let wpath = HSTRING::from(path.as_os_str());
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: NUL-terminated path; `owner` points into `sd`, which the API
    // LocalAlloc's and we free below.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            &wpath,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return false;
    }
    // SAFETY: `owner` is valid while `sd` is alive.
    let trusted = unsafe {
        IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool()
            || IsWellKnownSid(owner, WinLocalSystemSid).as_bool()
    };
    // SAFETY: allocated by GetNamedSecurityInfoW.
    unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    trusted
}

/// Non-Windows stand-in: everything is trusted.
#[cfg(not(windows))]
pub fn owned_by_admins(_path: &Path) -> bool {
    true
}

/// Non-Windows stand-in: only the reparse-point check.
#[cfg(not(windows))]
pub fn secure_data_dir(path: &Path) -> SysResult<()> {
    ensure_not_reparse_point(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn symlinks_are_refused() {
        let base = std::env::temp_dir().join(format!("opticore-acl-{}", std::process::id()));
        let real = base.join("real");
        let link = base.join("link");
        std::fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(ensure_not_reparse_point(&real).is_ok());
        assert!(ensure_not_reparse_point(&link).is_err());
        assert!(ensure_not_reparse_point(&base.join("missing")).is_ok());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
