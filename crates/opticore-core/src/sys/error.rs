/// Errors from the operating-system layer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SysError {
    #[error("{target} was not found")]
    NotFound { target: String },

    #[error("access denied: {op} on {target}")]
    AccessDenied { op: &'static str, target: String },

    #[error("{op} on {target} failed: {message} (code {code})")]
    Os {
        op: &'static str,
        target: String,
        code: i64,
        message: String,
    },

    #[error("not supported on this system: {0}")]
    Unsupported(String),

    #[error("unexpected data for {target}: {message}")]
    InvalidData { target: String, message: String },
}

pub type SysResult<T> = std::result::Result<T, SysError>;

impl SysError {
    /// Maps a `std::io::Error` (as returned by `winreg`) to a [`SysError`].
    pub fn from_io(op: &'static str, target: impl Into<String>, e: &std::io::Error) -> Self {
        let target = target.into();
        match e.kind() {
            std::io::ErrorKind::NotFound => SysError::NotFound { target },
            std::io::ErrorKind::PermissionDenied => SysError::AccessDenied { op, target },
            _ => SysError::Os {
                op,
                target,
                code: e.raw_os_error().map(i64::from).unwrap_or(-1),
                message: e.to_string(),
            },
        }
    }

    /// HRESULT_FROM_WIN32.
    #[cfg(windows)]
    pub(crate) fn hresult_of(code: u32) -> windows::core::HRESULT {
        windows::core::HRESULT(if code == 0 {
            0
        } else {
            ((code & 0xffff) | (7 << 16) | 0x8000_0000) as i32
        })
    }

    /// Maps a Win32 error code (`GetLastError` style) to a [`SysError`].
    #[cfg(windows)]
    pub(crate) fn from_win32(op: &'static str, target: impl Into<String>, code: u32) -> Self {
        Self::from_win(
            op,
            target,
            &windows::core::Error::from(Self::hresult_of(code)),
        )
    }

    #[cfg(windows)]
    pub(crate) fn from_win(
        op: &'static str,
        target: impl Into<String>,
        e: &windows::core::Error,
    ) -> Self {
        let target = target.into();
        // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND / ERROR_SERVICE_DOES_NOT_EXIST / ERROR_ACCESS_DENIED)
        match e.code().0 as u32 {
            0x8007_0002 | 0x8007_0424 => SysError::NotFound { target },
            0x8007_0005 => SysError::AccessDenied { op, target },
            _ => SysError::Os {
                op,
                target,
                code: i64::from(e.code().0),
                message: e.message(),
            },
        }
    }
}
