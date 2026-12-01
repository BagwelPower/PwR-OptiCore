//! Power schemes behind the [`PowerBackend`] trait.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::error::{SysError, SysResult};

/// A GUID in the usual `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Guid(pub u128);

impl Guid {
    /// Built-in "Balanced" scheme.
    pub const BALANCED: Guid = Guid(0x381b4222_f694_41f0_9685_ff5bb260df2e);
    /// Built-in "High performance" scheme.
    pub const HIGH_PERFORMANCE: Guid = Guid(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
    /// Built-in "Power saver" scheme.
    pub const POWER_SAVER: Guid = Guid(0xa1841308_3541_4fab_bc81_f71556f20b4a);
    /// Hidden "Ultimate Performance" template (Windows 10 1803+); it must be
    /// duplicated before it can be activated.
    pub const ULTIMATE_PERFORMANCE: Guid = Guid(0xe9a42b02_d5df_448d_aa00_03f14749eb61);
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = self.0;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            (v >> 96) as u32,
            (v >> 80) as u16,
            (v >> 64) as u16,
            (v >> 48) as u16,
            v & 0xffff_ffff_ffff
        )
    }
}

impl FromStr for Guid {
    type Err = SysError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex: String = s
            .trim_matches(|c| c == '{' || c == '}')
            .chars()
            .filter(|c| *c != '-')
            .collect();
        if hex.len() != 32 {
            return Err(SysError::InvalidData {
                target: "GUID".into(),
                message: s.into(),
            });
        }
        u128::from_str_radix(&hex, 16)
            .map(Guid)
            .map_err(|_| SysError::InvalidData {
                target: "GUID".into(),
                message: s.into(),
            })
    }
}

impl Serialize for Guid {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Guid {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerScheme {
    pub guid: Guid,
    pub name: String,
}

pub trait PowerBackend: Send + Sync {
    fn active_scheme(&self) -> SysResult<Guid>;
    fn set_active_scheme(&self, guid: Guid) -> SysResult<()>;
    fn list_schemes(&self) -> SysResult<Vec<PowerScheme>>;
    /// Copies `source` into a new scheme and returns its GUID.
    fn duplicate_scheme(&self, source: Guid) -> SysResult<Guid>;
    fn delete_scheme(&self, guid: Guid) -> SysResult<()>;
    /// Friendly name of a scheme, including hidden templates such as
    /// Ultimate Performance. `None` if it does not exist.
    fn scheme_name(&self, guid: Guid) -> SysResult<Option<String>>;
}

#[cfg(windows)]
pub use native::NativePower;

#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{
        ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HLOCAL, LocalFree, WIN32_ERROR,
    };
    use windows::Win32::System::Power::*;
    use windows::core::GUID;

    use super::*;

    #[derive(Debug, Default)]
    pub struct NativePower;

    fn check(op: &'static str, target: impl Into<String>, rc: WIN32_ERROR) -> SysResult<()> {
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(SysError::from_win32(op, target, rc.0))
        }
    }

    fn to_win(g: Guid) -> GUID {
        GUID::from_u128(g.0)
    }

    fn from_win(g: &GUID) -> Guid {
        Guid(g.to_u128())
    }

    /// Takes ownership of a LocalAlloc'ed GUID pointer returned by the API.
    ///
    /// # Safety
    /// `p` must be a non-null pointer to a GUID allocated with LocalAlloc.
    unsafe fn take_local_guid(p: *mut GUID) -> Guid {
        // SAFETY: guaranteed by the caller.
        let g = from_win(unsafe { &*p });
        // SAFETY: the pointer was LocalAlloc'ed by the power API and is not
        // used afterwards.
        unsafe { LocalFree(Some(HLOCAL(p.cast()))) };
        g
    }

    fn friendly_name(g: &GUID) -> Option<String> {
        let mut name_size = 0u32;
        // SAFETY: size query with a null buffer.
        let rc = unsafe { PowerReadFriendlyName(None, Some(g), None, None, None, &mut name_size) };
        if rc != ERROR_SUCCESS || name_size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (name_size as usize).div_ceil(2).max(1)];
        let mut bytes = (buf.len() * 2) as u32;
        // SAFETY: `buf` holds `bytes` bytes and outlives the call.
        let rc = unsafe {
            PowerReadFriendlyName(
                None,
                Some(g),
                None,
                None,
                Some(buf.as_mut_ptr().cast()),
                &mut bytes,
            )
        };
        (rc == ERROR_SUCCESS).then(|| {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end])
        })
    }

    impl PowerBackend for NativePower {
        fn scheme_name(&self, guid: Guid) -> SysResult<Option<String>> {
            Ok(friendly_name(&to_win(guid)))
        }

        fn active_scheme(&self) -> SysResult<Guid> {
            let mut p: *mut GUID = std::ptr::null_mut();
            // SAFETY: `p` is a valid out pointer.
            check("read active power scheme", "power", unsafe {
                PowerGetActiveScheme(None, &mut p)
            })?;
            if p.is_null() {
                return Err(SysError::InvalidData {
                    target: "power".into(),
                    message: "no active scheme".into(),
                });
            }
            // SAFETY: success with a non-null LocalAlloc'ed GUID.
            Ok(unsafe { take_local_guid(p) })
        }

        fn set_active_scheme(&self, guid: Guid) -> SysResult<()> {
            let g = to_win(guid);
            // SAFETY: `g` lives across the call.
            check("activate power scheme", guid.to_string(), unsafe {
                PowerSetActiveScheme(None, Some(&g))
            })?;
            tracing::info!(%guid, "power scheme activated");
            Ok(())
        }

        fn list_schemes(&self) -> SysResult<Vec<PowerScheme>> {
            let mut out = Vec::new();
            for index in 0.. {
                let mut g = GUID::zeroed();
                let mut size = std::mem::size_of::<GUID>() as u32;
                // SAFETY: the buffer is a GUID of the advertised size.
                let rc = unsafe {
                    PowerEnumerate(
                        None,
                        None,
                        None,
                        ACCESS_SCHEME,
                        index,
                        Some(std::ptr::from_mut(&mut g).cast()),
                        &mut size,
                    )
                };
                if rc == ERROR_NO_MORE_ITEMS {
                    break;
                }
                check("enumerate power schemes", "power", rc)?;

                let mut name_size = 0u32;
                // SAFETY: size query with a null buffer.
                let _ = unsafe {
                    PowerReadFriendlyName(None, Some(&g), None, None, None, &mut name_size)
                };
                let mut buf = vec![0u16; (name_size as usize).div_ceil(2).max(1)];
                let mut bytes = (buf.len() * 2) as u32;
                // SAFETY: `buf` holds `bytes` bytes and outlives the call.
                let rc = unsafe {
                    PowerReadFriendlyName(
                        None,
                        Some(&g),
                        None,
                        None,
                        Some(buf.as_mut_ptr().cast()),
                        &mut bytes,
                    )
                };
                let name = if rc == ERROR_SUCCESS {
                    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    String::from_utf16_lossy(&buf[..end])
                } else {
                    String::new()
                };
                out.push(PowerScheme {
                    guid: from_win(&g),
                    name,
                });
            }
            Ok(out)
        }

        fn duplicate_scheme(&self, source: Guid) -> SysResult<Guid> {
            let src = to_win(source);
            let mut p: *mut GUID = std::ptr::null_mut();
            // SAFETY: `src` lives across the call; `p` receives a LocalAlloc'ed GUID.
            check("duplicate power scheme", source.to_string(), unsafe {
                PowerDuplicateScheme(None, &src, &mut p)
            })?;
            if p.is_null() {
                return Err(SysError::InvalidData {
                    target: source.to_string(),
                    message: "duplicate returned no GUID".into(),
                });
            }
            // SAFETY: success with a non-null LocalAlloc'ed GUID.
            let new = unsafe { take_local_guid(p) };
            tracing::info!(%source, %new, "power scheme duplicated");
            Ok(new)
        }

        fn delete_scheme(&self, guid: Guid) -> SysResult<()> {
            let g = to_win(guid);
            // SAFETY: `g` lives across the call.
            check("delete power scheme", guid.to_string(), unsafe {
                PowerDeleteScheme(None, &g)
            })?;
            tracing::info!(%guid, "power scheme deleted");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_text_round_trip() {
        let s = Guid::BALANCED.to_string();
        assert_eq!(s, "381b4222-f694-41f0-9685-ff5bb260df2e");
        assert_eq!(s.parse::<Guid>().unwrap(), Guid::BALANCED);
        assert_eq!(
            "{8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C}"
                .parse::<Guid>()
                .unwrap(),
            Guid::HIGH_PERFORMANCE
        );
        assert!("nope".parse::<Guid>().is_err());
        let json = serde_json::to_string(&Guid::POWER_SAVER).unwrap();
        assert_eq!(
            serde_json::from_str::<Guid>(&json).unwrap(),
            Guid::POWER_SAVER
        );
    }
}
