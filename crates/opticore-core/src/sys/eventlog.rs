//! Event Log access (only what the metrics need).

use super::error::SysResult;

/// Channel holding boot performance events.
pub const BOOT_PERF_CHANNEL: &str = "Microsoft-Windows-Diagnostics-Performance/Operational";

/// The XML of the most recent event with `event_id` in `channel`, or
/// `Ok(None)` if the channel has no such event. A missing or disabled
/// channel is an error.
pub fn latest_event_xml(channel: &str, event_id: u32) -> SysResult<Option<String>> {
    Ok(latest_events_xml(channel, event_id, 1)?.into_iter().next())
}

/// Up to `max` most recent events with `event_id`, newest first.
#[cfg(windows)]
pub fn latest_events_xml(channel: &str, event_id: u32, max: usize) -> SysResult<Vec<String>> {
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::EventLog::{
        EVT_HANDLE, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection,
    };
    use windows::core::HSTRING;

    use super::error::SysError;

    use EventHandle as Handle;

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

    let mut out = Vec::new();
    while out.len() < max {
        let mut events = [0isize; 1];
        let mut returned = 0u32;
        // SAFETY: `events` has room for one handle; timeout 5 s.
        if let Err(e) = unsafe { EvtNext(query.0, &mut events, 5000, 0, &mut returned) } {
            if e.code() == SysError::hresult_of(ERROR_NO_MORE_ITEMS.0) {
                break;
            }
            return Err(SysError::from_win("read event log", channel, &e));
        }
        if returned == 0 {
            break;
        }
        let event = Handle(EVT_HANDLE(events[0]));
        out.push(render(&event, channel)?);
    }
    Ok(out)
}

#[cfg(windows)]
fn render(event: &EventHandle, channel: &str) -> SysResult<String> {
    use windows::Win32::System::EventLog::{EvtRender, EvtRenderEventXml};

    use super::error::SysError;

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
    Ok(String::from_utf16_lossy(&buf[..end]))
}

#[cfg(windows)]
struct EventHandle(windows::Win32::System::EventLog::EVT_HANDLE);

#[cfg(windows)]
impl Drop for EventHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from EvtQuery/EvtNext and is closed once.
        let _ = unsafe { windows::Win32::System::EventLog::EvtClose(self.0) };
    }
}

/// Non-Windows stand-in: no event log. With `OPTICORE_DEMO_BOOTS` set
/// (development only) a few sample boot events are returned so the UI can
/// be looked at.
#[cfg(not(windows))]
pub fn latest_events_xml(channel: &str, event_id: u32, max: usize) -> SysResult<Vec<String>> {
    if event_id == 100 && std::env::var_os("OPTICORE_DEMO_BOOTS").is_some() {
        let samples = [41_200u64, 47_900, 39_500, 52_300, 44_100, 38_700, 36_900];
        return Ok(samples
            .iter()
            .enumerate()
            .take(max)
            .map(|(i, ms)| {
                format!(
                    "<Event><System><TimeCreated SystemTime='2026-11-{:02}T08:00:00Z'/></System><EventData><Data Name='BootTime'>{ms}</Data><Data Name='MainPathBootTime'>{}</Data><Data Name='BootPostBootTime'>{}</Data></EventData></Event>",
                    30 - i,
                    ms / 3,
                    ms - ms / 3
                )
            })
            .collect());
    }
    Err(super::error::SysError::Unsupported(format!(
        "event log channel {channel}"
    )))
}
