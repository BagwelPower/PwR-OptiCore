//! Who is signed in versus who this process runs as.
//!
//! When a standard user approves the UAC prompt with *another*
//! administrator's password, the elevated app runs as that administrator and
//! `HKEY_CURRENT_USER` is the administrator's hive. Per-user settings
//! (startup items, privacy options, Game Mode, the user Temp folder) must
//! instead go to the person at the keyboard.
//!
//! We find that person through the shell (`explorer.exe`) running in our
//! session: its token gives the user's SID — whose hive is loaded at
//! `HKEY_USERS\<SID>` while they are signed in — and lets
//! `SHGetKnownFolderPath` resolve that user's folders.

/// The signed-in user, when it differs from the process user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherUser {
    pub sid: String,
    pub session_user: String,
    pub process_user: String,
}

/// Detects a signed-in user different from the process user and, if found,
/// remembers their token for per-user Known Folder lookups. Call once at
/// start-up, before any per-user path is resolved.
#[cfg(windows)]
pub fn detect_other_user() -> Option<OtherUser> {
    let token = native::shell_token()?;
    let session_sid = native::token_sid(token.0)?;
    let process_sid = native::process_sid()?;
    if session_sid.eq_ignore_ascii_case(&process_sid) {
        return None;
    }
    let names = native::names();
    super::known_folders::set_user_token(token);
    Some(OtherUser {
        sid: session_sid,
        session_user: names.0.unwrap_or_default(),
        process_user: names.1.unwrap_or_default(),
    })
}

#[cfg(not(windows))]
pub fn detect_other_user() -> Option<OtherUser> {
    None
}

/// Whether this process runs with administrator rights (elevated token).
#[cfg(windows)]
pub fn is_elevated() -> bool {
    native::is_elevated()
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    true
}

/// String SID of the user this process runs as.
#[cfg(windows)]
pub fn process_user_sid() -> Option<String> {
    native::process_sid()
}

#[cfg(not(windows))]
pub fn process_user_sid() -> Option<String> {
    Some("S-1-5-21-0-0-0-1000".into())
}

/// Maps a key in the current-user hive to its location for `user_sid`
/// (`HKEY_USERS\<sid>\path`). Pure, so it is tested on every platform.
pub fn user_hive_path(user_sid: Option<&str>, path: &str) -> Option<String> {
    user_sid.map(|sid| format!("{sid}\\{}", path.trim_start_matches('\\')))
}

#[cfg(windows)]
pub(crate) mod native {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::RemoteDesktop::{
        ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTSFreeMemory,
        WTSQuerySessionInformationW, WTSUserName,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::System::WindowsProgramming::GetUserNameW;
    use windows::core::PWSTR;

    /// A token handle that is closed on drop unless leaked on purpose.
    pub struct Token(pub HANDLE);

    impl Drop for Token {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: the handle was opened by OpenProcessToken and is
                // closed exactly once.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: owned handle, closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    fn session_of(pid: u32) -> Option<u32> {
        let mut s = 0u32;
        // SAFETY: valid out pointer.
        unsafe { ProcessIdToSessionId(pid, &mut s) }.ok()?;
        Some(s)
    }

    /// Token of `explorer.exe` in our session (query + impersonate rights).
    pub fn shell_token() -> Option<Token> {
        // SAFETY: no arguments.
        let me = unsafe { GetCurrentProcessId() };
        let my_session = session_of(me)?;
        // SAFETY: snapshot of all processes; closed by `Handle`.
        let snap = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        // SAFETY: `entry` has dwSize set as required.
        let mut ok = unsafe { Process32FirstW(snap.0, &mut entry) }.is_ok();
        while ok {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if name.eq_ignore_ascii_case("explorer.exe")
                && session_of(entry.th32ProcessID) == Some(my_session)
            {
                // SAFETY: query-only access to a process in our session.
                if let Ok(p) = unsafe {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION,
                        false,
                        entry.th32ProcessID,
                    )
                } {
                    let p = Handle(p);
                    let mut t = HANDLE::default();
                    // SAFETY: valid process handle and out pointer.
                    if unsafe {
                        OpenProcessToken(
                            p.0,
                            TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_DUPLICATE,
                            &mut t,
                        )
                    }
                    .is_ok()
                    {
                        return Some(Token(t));
                    }
                }
            }
            // SAFETY: same snapshot and entry.
            ok = unsafe { Process32NextW(snap.0, &mut entry) }.is_ok();
        }
        None
    }

    /// String SID ("S-1-5-21-…") of a token's user.
    pub fn token_sid(token: HANDLE) -> Option<String> {
        let mut len = 0u32;
        // SAFETY: size query with no buffer.
        let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut len) };
        if len == 0 {
            return None;
        }
        // u64 storage keeps the TOKEN_USER suitably aligned.
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `len` bytes.
        unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr().cast()),
                len,
                &mut len,
            )
        }
        .ok()?;
        // SAFETY: the call above filled a TOKEN_USER at the start of `buf`.
        let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
        let mut s = PWSTR::null();
        // SAFETY: the SID points into `buf`, alive for the call; `s` is
        // LocalAlloc'ed by the API and freed below.
        unsafe { ConvertSidToStringSidW(user.User.Sid, &mut s) }.ok()?;
        // SAFETY: NUL-terminated string from the API.
        let sid = unsafe { s.to_string() }.ok();
        // SAFETY: allocated by ConvertSidToStringSidW.
        unsafe { LocalFree(Some(HLOCAL(s.0.cast()))) };
        sid
    }

    pub fn is_elevated() -> bool {
        use windows::Win32::Security::{TOKEN_ELEVATION, TokenElevation};
        let mut t = HANDLE::default();
        // SAFETY: pseudo-handle of the current process; valid out pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) }.is_err() {
            return false;
        }
        let t = Token(t);
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        // SAFETY: `e` is a TOKEN_ELEVATION of the advertised size.
        let ok = unsafe {
            GetTokenInformation(
                t.0,
                TokenElevation,
                Some(std::ptr::from_mut(&mut e).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            )
        }
        .is_ok();
        ok && e.TokenIsElevated != 0
    }

    pub fn process_sid() -> Option<String> {
        let mut t = HANDLE::default();
        // SAFETY: pseudo-handle of the current process; valid out pointer.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) }.ok()?;
        let t = Token(t);
        token_sid(t.0)
    }

    /// (session user name, process user name) for messages.
    pub fn names() -> (Option<String>, Option<String>) {
        let session = {
            let mut buf = PWSTR::null();
            let mut bytes = 0u32;
            // SAFETY: out pointers are valid; `buf` freed below.
            let ok = unsafe {
                WTSQuerySessionInformationW(
                    Some(WTS_CURRENT_SERVER_HANDLE),
                    u32::MAX,
                    WTSUserName,
                    &mut buf,
                    &mut bytes,
                )
            }
            .is_ok();
            if ok {
                // SAFETY: NUL-terminated string returned by the call.
                let s = unsafe { buf.to_string() }.ok();
                // SAFETY: allocated by WTSQuerySessionInformationW.
                unsafe { WTSFreeMemory(buf.0.cast()) };
                s
            } else {
                None
            }
        };
        let process = {
            let mut name = [0u16; 257];
            let mut len = name.len() as u32;
            // SAFETY: `name` has `len` UTF-16 units of space.
            unsafe { GetUserNameW(Some(PWSTR(name.as_mut_ptr())), &mut len) }
                .ok()
                .map(|()| {
                    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                    String::from_utf16_lossy(&name[..end])
                })
        };
        (session, process)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hive_mapping() {
        assert_eq!(user_hive_path(None, r"Software\X"), None);
        assert_eq!(
            user_hive_path(Some("S-1-5-21-1"), r"\Software\X"),
            Some(r"S-1-5-21-1\Software\X".into())
        );
    }
}
