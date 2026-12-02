//! Shell helpers: shortcut targets and executable publishers.

use std::path::{Path, PathBuf};

/// Resolves a `.lnk` shortcut to its target path (without expanding it or
/// touching the target). `None` if it cannot be resolved.
#[cfg(windows)]
pub fn shortcut_target(lnk: &Path) -> Option<PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    let _com = super::com::ComApartment::enter().ok()?;
    // SAFETY: COM is initialised on this thread; standard shell CLSID/IID.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let file: IPersistFile = link.cast().ok()?;
    let path = HSTRING::from(lnk.as_os_str());
    // SAFETY: NUL-terminated path, read-only mode.
    unsafe { file.Load(&path, STGM_READ) }.ok()?;
    let mut buf = [0u16; 1024];
    // SAFETY: `buf` is writable for its whole length; find data not requested.
    unsafe { link.GetPath(&mut buf, std::ptr::null_mut(), 0) }.ok()?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..end])))
}

#[cfg(not(windows))]
pub fn shortcut_target(_lnk: &Path) -> Option<PathBuf> {
    None
}

/// `CompanyName` from an executable's version resource.
#[cfg(windows)]
pub fn file_publisher(path: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows::core::HSTRING;

    let wpath = HSTRING::from(path.as_os_str());
    // SAFETY: NUL-terminated path; the handle out-parameter is optional.
    let size = unsafe { GetFileVersionInfoSizeW(&wpath, None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` has exactly `size` bytes.
    unsafe { GetFileVersionInfoW(&wpath, None, size, data.as_mut_ptr().cast()) }.ok()?;

    let query = |sub: &str| -> Option<(*mut core::ffi::c_void, u32)> {
        let wsub = HSTRING::from(sub);
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: `data` holds a version block filled above and outlives the
        // returned pointer's use (it points into `data`).
        let ok =
            unsafe { VerQueryValueW(data.as_ptr().cast(), &wsub, &mut ptr, &mut len) }.as_bool();
        (ok && !ptr.is_null() && len > 0).then_some((ptr, len))
    };

    let mut langs = Vec::new();
    if let Some((ptr, len)) = query(r"\VarFileInfo\Translation") {
        let count = len as usize / 4;
        for i in 0..count {
            // SAFETY: the translation table is an array of (u16 lang, u16
            // codepage) pairs, `count` long, inside `data`.
            let (lang, cp) = unsafe {
                let p = ptr.cast::<u16>().add(i * 2);
                (p.read_unaligned(), p.add(1).read_unaligned())
            };
            langs.push(format!("{lang:04x}{cp:04x}"));
        }
    }
    langs.extend([
        "040904b0".to_owned(),
        "040904e4".to_owned(),
        "000004b0".to_owned(),
    ]);

    for l in langs {
        if let Some((ptr, len)) = query(&format!(r"\StringFileInfo\{l}\CompanyName")) {
            // SAFETY: VerQueryValueW returns a pointer to `len` UTF-16 units
            // (including the terminator) inside `data`.
            let units = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize) };
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            let s = String::from_utf16_lossy(&units[..end]).trim().to_owned();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn file_publisher(_path: &Path) -> Option<String> {
    None
}

/// Size (bytes) and item count of the Recycle Bin on the given drive roots
/// (for example `C:\`). Queried per drive: the documentation does not
/// guarantee that a NULL root still means "all drives" on current Windows.
#[cfg(windows)]
pub fn recycle_bin_info(roots: &[String]) -> Option<(u64, u64)> {
    use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    use windows::core::HSTRING;

    let mut total = (0u64, 0u64);
    let mut any = false;
    for root in roots {
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        let wroot = HSTRING::from(root.as_str());
        // SAFETY: NUL-terminated root path; `info` has cbSize set as the API
        // requires and is writable.
        if unsafe { SHQueryRecycleBinW(&wroot, &mut info) }.is_ok() {
            any = true;
            total.0 += u64::try_from(info.i64Size).unwrap_or(0);
            total.1 += u64::try_from(info.i64NumItems).unwrap_or(0);
        }
    }
    any.then_some(total)
}

#[cfg(not(windows))]
pub fn recycle_bin_info(_roots: &[String]) -> Option<(u64, u64)> {
    None
}

/// Empties the Recycle Bins of all drives (for the user this process runs
/// as), without confirmation, progress UI or sound — the app asks first.
#[cfg(windows)]
pub fn empty_recycle_bin() -> super::SysResult<()> {
    use windows::Win32::UI::Shell::{
        SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
    };
    use windows::core::PCWSTR;

    // SAFETY: NULL window and NULL root ("all Recycle Bins on all drives"
    // per the documentation).
    let r = unsafe {
        SHEmptyRecycleBinW(
            None,
            PCWSTR::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    };
    match r {
        Ok(()) => Ok(()),
        // An already empty bin reports E_UNEXPECTED on some versions.
        Err(e) if recycle_bin_info(&fixed_drive_roots()).is_some_and(|(_, n)| n == 0) => {
            tracing::debug!(error = %e, "recycle bin was already empty");
            Ok(())
        }
        Err(e) => Err(super::SysError::from_win(
            "empty recycle bin",
            "all drives",
            &e,
        )),
    }
}

#[cfg(not(windows))]
pub fn empty_recycle_bin() -> super::SysResult<()> {
    Err(super::SysError::Unsupported("recycle bin".into()))
}

/// Roots of local fixed drives ("C:\", "D:\" …).
pub fn fixed_drive_roots() -> Vec<String> {
    sysinfo::Disks::new_with_refreshed_list()
        .map(|d| {
            (&d).into_iter()
                .filter(|d| !d.is_removable())
                .map(|d| d.mount_point().display().to_string())
                .filter(|m| m.len() <= 3 && m.ends_with('\\'))
                .collect()
        })
        .unwrap_or_default()
}
