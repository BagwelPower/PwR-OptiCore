//! Minimal HTTPS GET through WinHTTP, used only by the update check.
//!
//! WinHTTP is part of Windows: it uses the system's TLS stack, certificate
//! store and proxy settings, so no TLS crate is bundled. Only `https://`
//! requests to a fixed host are made (see `crate::update`).

use super::{SysError, SysResult};

/// Largest response accepted (the releases list is a few tens of KB).
pub const MAX_BODY: usize = 2 * 1024 * 1024;

/// GETs `https://{host}{path}` and returns the body if the status is 200.
#[cfg(windows)]
pub fn get(host: &str, path: &str, user_agent: &str, accept: &str) -> SysResult<Vec<u8>> {
    use std::ffi::c_void;
    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{HSTRING, PCWSTR};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the handle came from WinHttpOpen/Connect/OpenRequest,
                // is non-null and is closed exactly once here.
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let target = format!("https://{host}{path}");
    let last = |op: &'static str| {
        SysError::from_win(op, target.clone(), &windows::core::Error::from_thread())
    };
    let checked = |h: *mut c_void, op: &'static str| {
        if h.is_null() {
            Err(last(op))
        } else {
            Ok(Handle(h))
        }
    };

    // SAFETY: all strings are HSTRINGs that outlive the calls; null proxy
    // arguments are allowed with AUTOMATIC_PROXY (Windows 8.1+).
    let session = checked(
        unsafe {
            WinHttpOpen(
                &HSTRING::from(user_agent),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;
    // SAFETY: valid session handle; timeouts in milliseconds.
    unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000) }
        .map_err(|e| SysError::from_win("WinHttpSetTimeouts", target.clone(), &e))?;
    // SAFETY: valid session handle and host string.
    let connect = checked(
        unsafe { WinHttpConnect(session.0, &HSTRING::from(host), 443, 0) },
        "WinHttpConnect",
    )?;
    let accept_w = HSTRING::from(accept);
    let accept_types = [PCWSTR(accept_w.as_ptr()), PCWSTR::null()];
    // SAFETY: valid connect handle; `accept_types` is a null-terminated
    // array of strings that live until the end of this function.
    let request = checked(
        unsafe {
            WinHttpOpenRequest(
                connect.0,
                &HSTRING::from("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                accept_types.as_ptr(),
                WINHTTP_FLAG_SECURE,
            )
        },
        "WinHttpOpenRequest",
    )?;
    // SAFETY: valid request handle, no extra headers or body.
    unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }
        .map_err(|e| SysError::from_win("WinHttpSendRequest", target.clone(), &e))?;
    // SAFETY: valid request handle after a successful send.
    unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
        .map_err(|e| SysError::from_win("WinHttpReceiveResponse", target.clone(), &e))?;

    let mut status: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `status` is a u32 buffer of `size` bytes, as requested by
    // WINHTTP_QUERY_FLAG_NUMBER.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| SysError::from_win("WinHttpQueryHeaders", target.clone(), &e))?;
    if status != 200 {
        return Err(SysError::InvalidData {
            target,
            message: format!("HTTP status {status}"),
        });
    }

    let mut body = Vec::new();
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let mut read: u32 = 0;
        // SAFETY: `buf` is writable for `buf.len()` bytes; `read` receives
        // the number of bytes written.
        unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut read,
            )
        }
        .map_err(|e| SysError::from_win("WinHttpReadData", target.clone(), &e))?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(buf.get(..read as usize).unwrap_or_default());
        if body.len() > MAX_BODY {
            return Err(SysError::InvalidData {
                target,
                message: "response too large".into(),
            });
        }
    }
    Ok(body)
}

/// Off Windows (development only): `OPTICORE_DEMO_UPDATE` names a JSON file
/// that stands in for the response; otherwise the check is unsupported.
#[cfg(not(windows))]
pub fn get(_host: &str, _path: &str, _user_agent: &str, _accept: &str) -> SysResult<Vec<u8>> {
    match std::env::var_os("OPTICORE_DEMO_UPDATE") {
        Some(p) => std::fs::read(&p)
            .map_err(|e| SysError::from_io("read", p.to_string_lossy().into_owned(), &e)),
        None => Err(SysError::Unsupported(
            "HTTP is only implemented on Windows".into(),
        )),
    }
}
