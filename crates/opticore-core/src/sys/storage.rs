//! Physical disk health as reported by Windows' storage stack
//! (WMI class `MSFT_PhysicalDisk` in `root\Microsoft\Windows\Storage`,
//! Windows 8+). `HealthStatus`: 0 Healthy, 1 Warning, 2 Unhealthy,
//! 5 Unknown. `MediaType`: 3 HDD, 4 SSD, 5 SCM, 0 unspecified.

use super::SysResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskHealth {
    Healthy,
    Warning,
    Unhealthy,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalDisk {
    pub name: String,
    pub health: DiskHealth,
    /// `Some(true)` SSD, `Some(false)` HDD, `None` unknown.
    pub ssd: Option<bool>,
}

pub fn health_from(code: i32) -> DiskHealth {
    match code {
        0 => DiskHealth::Healthy,
        1 => DiskHealth::Warning,
        2 => DiskHealth::Unhealthy,
        _ => DiskHealth::Unknown,
    }
}

#[cfg(windows)]
pub fn physical_disks() -> SysResult<Vec<PhysicalDisk>> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE,
        RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::System::Wmi::{
        IWbemClassObject, IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
        WBEM_INFINITE, WbemLocator,
    };
    use windows::core::{BSTR, w};

    use super::com::ComApartment;
    use super::error::SysError;

    const NS: &str = r"ROOT\Microsoft\Windows\Storage";
    let err = |op: &'static str, e: &windows::core::Error| SysError::from_win(op, NS, e);
    let _com = ComApartment::enter()?;
    // SAFETY: COM is initialised on this thread; class and interface ids
    // come from the WMI headers.
    let locator: IWbemLocator =
        unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| err("create WMI locator", &e))?;
    let empty = BSTR::new();
    // SAFETY: valid locator; BSTR arguments live across the call; empty
    // user/password mean the current security context.
    let services =
        unsafe { locator.ConnectServer(&BSTR::from(NS), &empty, &empty, &empty, 0, &empty, None) }
            .map_err(|e| err("connect WMI", &e))?;
    // SAFETY: valid proxy; standard values for local WMI calls (RPC_C_AUTHN_WINNT = 10, RPC_C_AUTHZ_NONE = 0).
    unsafe {
        CoSetProxyBlanket(
            &services,
            10,
            0,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
    .map_err(|e| err("set WMI security", &e))?;
    // SAFETY: valid services proxy; BSTRs live across the call.
    let rows = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT FriendlyName, MediaType, HealthStatus FROM MSFT_PhysicalDisk"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .map_err(|e| err("query physical disks", &e))?;

    let get_i32 = |obj: &IWbemClassObject, name: windows::core::PCWSTR| -> Option<i32> {
        let mut v = VARIANT::default();
        // SAFETY: valid object; `v` receives a copy of the property.
        unsafe { obj.Get(name, 0, &mut v, None, None) }.ok()?;
        i32::try_from(&v)
            .ok()
            .or_else(|| u32::try_from(&v).ok().map(|x| x as i32))
            .or_else(|| u16::try_from(&v).ok().map(i32::from))
    };
    let mut out = Vec::new();
    for _ in 0..64 {
        let mut row = [None];
        let mut returned = 0u32;
        // SAFETY: valid enumerator; `row` has room for one object.
        let hr = unsafe { rows.Next(WBEM_INFINITE, &mut row, &mut returned) };
        if hr.is_err() || returned == 0 {
            break;
        }
        let Some(obj) = row[0].take() else { break };
        let mut name = VARIANT::default();
        // SAFETY: valid object; `name` receives a copy of the property.
        let name = unsafe { obj.Get(w!("FriendlyName"), 0, &mut name, None, None) }
            .ok()
            .and_then(|()| BSTR::try_from(&name).ok())
            .map(|b| b.display().to_string())
            .unwrap_or_default();
        let health = health_from(get_i32(&obj, w!("HealthStatus")).unwrap_or(5));
        let ssd = match get_i32(&obj, w!("MediaType")) {
            Some(4) | Some(5) => Some(true),
            Some(3) => Some(false),
            _ => None,
        };
        out.push(PhysicalDisk { name, health, ssd });
    }
    tracing::info!(?out, "physical disks");
    Ok(out)
}

/// Off Windows: one healthy SSD with `OPTICORE_DEMO_HARDWARE`, else none.
#[cfg(not(windows))]
pub fn physical_disks() -> SysResult<Vec<PhysicalDisk>> {
    Ok(if std::env::var_os("OPTICORE_DEMO_HARDWARE").is_some() {
        vec![PhysicalDisk {
            name: "NVMe SSD 256GB".into(),
            health: DiskHealth::Healthy,
            ssd: Some(true),
        }]
    } else {
        Vec::new()
    })
}
