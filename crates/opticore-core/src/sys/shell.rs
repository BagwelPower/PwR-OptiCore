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
