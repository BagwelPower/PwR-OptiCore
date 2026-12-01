//! Event Log access (only what the metrics need).

use super::error::SysResult;

/// Channel holding boot performance events.
pub const BOOT_PERF_CHANNEL: &str = "Microsoft-Windows-Diagnostics-Performance/Operational";

/// The XML of the most recent event with `event_id` in `channel`, or
/// `Ok(None)` if the channel has no such event. A missing or disabled
/// channel is reported as an error by the caller-visible `SysError`.
#[cfg(windows)]
pub fn latest_event_xml(channel: &str, event_id: u32) -> SysResult<Option<String>> {
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::EventLog::{
        EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection,
        EvtRender, EvtRenderEventXml,
    };
    use windows::core::HSTRING;

    use super::error::SysError;

    struct Handle(EVT_HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from EvtQuery/EvtNext and is closed once.
            let _ = unsafe { EvtClose(self.0) };
        }
    }

    let wchannel = HSTRING::from(channel);
    let wquery = HSTRING::from(format!("*[System[(EventID={event_id})]]"));
    // SAFETY: both strings are NUL-terminated and outlive the call; local session.
    let query = unsafe {
        EvtQuery(
            None,
            &wchannel,
            &wquery,
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }
    .map_err(|e| SysError::from_win("query event log", channel, &e))?;
    let query = Handle(query);

    let mut events = [0isize; 1];
    let mut returned = 0u32;
    // SAFETY: `events` has room for one handle; timeout 5 s.
    if let Err(e) = unsafe { EvtNext(query.0, &mut events, 5000, 0, &mut returned) } {
        if e.code() == SysError::hresult_of(ERROR_NO_MORE_ITEMS.0) {
            return Ok(None);
        }
        return Err(SysError::from_win("read event log", channel, &e));
    }
    if returned == 0 {
        return Ok(None);
    }
    let event = Handle(EVT_HANDLE(events[0]));

    let mut used = 0u32;
    let mut props = 0u32;
    // SAFETY: size query with no buffer; the expected "insufficient
    // buffer" error is ignored and `used` receives the size in bytes.
    let _ = unsafe {
        EvtRender(
            None,
            event.0,
            EvtRenderEventXml.0,
            0,
            None,
            &mut used,
            &mut props,
        )
    };
    let mut buf = vec![0u16; (used as usize).div_ceil(2) + 1];
    let size = (buf.len() * 2) as u32;
    // SAFETY: `buf` holds `size` bytes and outlives the call.
    unsafe {
        EvtRender(
            None,
            event.0,
            EvtRenderEventXml.0,
            size,
            Some(buf.as_mut_ptr().cast()),
            &mut used,
            &mut props,
        )
    }
    .map_err(|e| SysError::from_win("render event", channel, &e))?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(Some(String::from_utf16_lossy(&buf[..end])))
}

/// Non-Windows stand-in: no event log.
#[cfg(not(windows))]
pub fn latest_event_xml(channel: &str, _event_id: u32) -> SysResult<Option<String>> {
    Err(super::error::SysError::Unsupported(format!(
        "event log channel {channel}"
    )))
}
