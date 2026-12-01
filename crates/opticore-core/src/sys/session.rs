//! Who is logged on versus who this process runs as.
//!
//! When a standard user approves the UAC prompt with *another* administrator's
//! password, the elevated app runs as that administrator. Per-user settings
//! (HKCU: startup items, privacy options, user temp folder) then belong to the
//! administrator, not to the person at the keyboard. We detect this and warn.

/// The logged-on (session) user and the process user, if they differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMismatch {
    pub session_user: String,
    pub process_user: String,
}

#[cfg(windows)]
pub fn user_mismatch() -> Option<UserMismatch> {
    use windows::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
    };
    use windows::Win32::System::WindowsProgramming::GetUserNameW;
    use windows::core::PWSTR;

    const WTS_CURRENT_SESSION: u32 = u32::MAX;

    let mut buf = PWSTR::null();
    let mut bytes = 0u32;
    // SAFETY: out pointers are valid; on success `buf` is allocated by WTS
    // and freed with WTSFreeMemory below.
    unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            WTS_CURRENT_SESSION,
            WTSUserName,
            &mut buf,
            &mut bytes,
        )
    }
    .ok()?;
    // SAFETY: `buf` is a NUL-terminated string returned by the call above.
    let session_user = unsafe { buf.to_string() }.unwrap_or_default();
    // SAFETY: allocated by WTSQuerySessionInformationW, freed once.
    unsafe { WTSFreeMemory(buf.0.cast()) };

    let mut name = [0u16; 257];
    let mut len = name.len() as u32;
    // SAFETY: `name` has `len` UTF-16 units of space.
    unsafe { GetUserNameW(Some(PWSTR(name.as_mut_ptr())), &mut len) }.ok()?;
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let process_user = String::from_utf16_lossy(&name[..end]);

    (!session_user.is_empty() && !session_user.eq_ignore_ascii_case(&process_user)).then_some(
        UserMismatch {
            session_user,
            process_user,
        },
    )
}

#[cfg(not(windows))]
pub fn user_mismatch() -> Option<UserMismatch> {
    None
}
