//! Registry access behind the [`RegistryBackend`] trait.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::error::SysResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Hive {
    #[serde(rename = "HKLM")]
    LocalMachine,
    #[serde(rename = "HKCU")]
    CurrentUser,
}

/// A registry key: hive + path (backslash separated, no leading slash).
/// Paths are compared case-insensitively, like Windows does.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegKey {
    pub hive: Hive,
    pub path: String,
}

impl RegKey {
    pub fn new(hive: Hive, path: impl Into<String>) -> Self {
        Self {
            hive,
            path: path.into(),
        }
    }
    pub fn hklm(path: impl Into<String>) -> Self {
        Self::new(Hive::LocalMachine, path)
    }
    pub fn hkcu(path: impl Into<String>) -> Self {
        Self::new(Hive::CurrentUser, path)
    }

    /// Case-insensitive identity used for comparisons and map keys.
    pub fn normalized(&self) -> (Hive, String) {
        (self.hive, self.path.trim_matches('\\').to_lowercase())
    }

    /// The parent key, or `None` for a top-level key.
    pub fn parent(&self) -> Option<RegKey> {
        let p = self.path.trim_matches('\\');
        p.rfind('\\').map(|i| RegKey::new(self.hive, &p[..i]))
    }
}

impl PartialEq for RegKey {
    fn eq(&self, other: &Self) -> bool {
        self.normalized() == other.normalized()
    }
}
impl Eq for RegKey {}

impl fmt::Display for RegKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hive = match self.hive {
            Hive::LocalMachine => "HKLM",
            Hive::CurrentUser => "HKCU",
        };
        write!(f, "{hive}\\{}", self.path)
    }
}

/// A typed registry value. Stored in the journal, so the serialized form is
/// part of the on-disk format: do not rename variants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum RegValue {
    #[serde(rename = "REG_DWORD")]
    Dword(u32),
    #[serde(rename = "REG_QWORD")]
    Qword(u64),
    #[serde(rename = "REG_SZ")]
    String(String),
    #[serde(rename = "REG_EXPAND_SZ")]
    ExpandString(String),
    #[serde(rename = "REG_MULTI_SZ")]
    MultiString(Vec<String>),
    #[serde(rename = "REG_BINARY")]
    Binary(Vec<u8>),
    /// Any other type (REG_NONE, REG_LINK...), kept verbatim so it can be
    /// restored exactly.
    #[serde(rename = "RAW")]
    Raw { vtype: u32, bytes: Vec<u8> },
}

impl fmt::Display for RegValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegValue::Dword(v) => write!(f, "REG_DWORD {v}"),
            RegValue::Qword(v) => write!(f, "REG_QWORD {v}"),
            RegValue::String(s) => write!(f, "REG_SZ {s:?}"),
            RegValue::ExpandString(s) => write!(f, "REG_EXPAND_SZ {s:?}"),
            RegValue::MultiString(v) => write!(f, "REG_MULTI_SZ {v:?}"),
            RegValue::Binary(b) => write!(f, "REG_BINARY {} bytes", b.len()),
            RegValue::Raw { vtype, bytes } => write!(f, "type {vtype}, {} bytes", bytes.len()),
        }
    }
}

// Windows registry type codes (winnt.h).
pub(crate) const REG_SZ: u32 = 1;
pub(crate) const REG_EXPAND_SZ: u32 = 2;
pub(crate) const REG_BINARY: u32 = 3;
pub(crate) const REG_DWORD: u32 = 4;
pub(crate) const REG_MULTI_SZ: u32 = 7;
pub(crate) const REG_QWORD: u32 = 11;

impl RegValue {
    /// Converts raw registry data into a typed value. Malformed data (for
    /// example a DWORD with the wrong length) is kept as [`RegValue::Raw`]
    /// so it can still be restored byte for byte.
    pub fn from_raw(vtype: u32, bytes: &[u8]) -> Self {
        let raw = || RegValue::Raw {
            vtype,
            bytes: bytes.to_vec(),
        };
        match vtype {
            REG_DWORD => <[u8; 4]>::try_from(bytes)
                .map_or_else(|_| raw(), |b| RegValue::Dword(u32::from_le_bytes(b))),
            REG_QWORD => <[u8; 8]>::try_from(bytes)
                .map_or_else(|_| raw(), |b| RegValue::Qword(u64::from_le_bytes(b))),
            REG_SZ | REG_EXPAND_SZ => match decode_utf16(bytes) {
                Some(units) => {
                    let s = String::from_utf16_lossy(trim_nul(&units));
                    if vtype == REG_SZ {
                        RegValue::String(s)
                    } else {
                        RegValue::ExpandString(s)
                    }
                }
                None => raw(),
            },
            REG_MULTI_SZ => match decode_utf16(bytes) {
                Some(units) => RegValue::MultiString(
                    units
                        .split(|&u| u == 0)
                        .filter(|s| !s.is_empty())
                        .map(String::from_utf16_lossy)
                        .collect(),
                ),
                None => raw(),
            },
            REG_BINARY => RegValue::Binary(bytes.to_vec()),
            _ => raw(),
        }
    }

    /// Converts the value to `(type, bytes)` as `RegSetValueExW` expects.
    pub fn to_raw(&self) -> (u32, Vec<u8>) {
        fn utf16z(s: &str) -> Vec<u8> {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect()
        }
        match self {
            RegValue::Dword(v) => (REG_DWORD, v.to_le_bytes().to_vec()),
            RegValue::Qword(v) => (REG_QWORD, v.to_le_bytes().to_vec()),
            RegValue::String(s) => (REG_SZ, utf16z(s)),
            RegValue::ExpandString(s) => (REG_EXPAND_SZ, utf16z(s)),
            RegValue::MultiString(v) => {
                let mut out: Vec<u8> = v.iter().flat_map(|s| utf16z(s)).collect();
                out.extend_from_slice(&[0, 0]);
                (REG_MULTI_SZ, out)
            }
            RegValue::Binary(b) => (REG_BINARY, b.clone()),
            RegValue::Raw { vtype, bytes } => (*vtype, bytes.clone()),
        }
    }

    pub fn as_dword(&self) -> Option<u32> {
        match self {
            RegValue::Dword(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            RegValue::String(s) | RegValue::ExpandString(s) => Some(s),
            _ => None,
        }
    }
}

fn decode_utf16(bytes: &[u8]) -> Option<Vec<u16>> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    Some(
        bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect(),
    )
}

fn trim_nul(units: &[u16]) -> &[u16] {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    &units[..end]
}

/// Registry operations used by the tweaks. Implemented natively on Windows
/// and by [`super::mock::MockSystem`] for tests.
pub trait RegistryBackend: Send + Sync {
    /// Reads a value; `Ok(None)` if the key or the value does not exist.
    fn get_value(&self, key: &RegKey, name: &str) -> SysResult<Option<RegValue>>;
    /// Writes a value, creating the key (and its parents) if needed.
    fn set_value(&self, key: &RegKey, name: &str, value: &RegValue) -> SysResult<()>;
    /// Deletes a value. Deleting a value or key that does not exist is not an error.
    fn delete_value(&self, key: &RegKey, name: &str) -> SysResult<()>;
    fn key_exists(&self, key: &RegKey) -> SysResult<bool>;
    /// Deletes `key` only if it has no values and no sub-keys. Returns
    /// whether it was deleted. A missing key returns `Ok(false)`.
    fn delete_key_if_empty(&self, key: &RegKey) -> SysResult<bool>;
    /// Names and values directly under `key` (empty if the key is missing).
    fn list_values(&self, key: &RegKey) -> SysResult<Vec<(String, RegValue)>>;
    /// Names of the direct sub-keys of `key` (empty if the key is missing).
    fn list_subkeys(&self, key: &RegKey) -> SysResult<Vec<String>>;
}

#[cfg(windows)]
pub use native::NativeRegistry;

#[cfg(windows)]
mod native {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE,
    };

    use super::*;
    use crate::sys::error::SysError;

    /// Real registry, always using the 64-bit view.
    ///
    /// With `user_sid` set, [`Hive::CurrentUser`] means the signed-in user's
    /// hive (`HKEY_USERS\<sid>`) instead of the process user's.
    #[derive(Debug, Default)]
    pub struct NativeRegistry {
        pub user_sid: Option<String>,
    }

    /// (root, path) for a key, honouring the user mapping.
    fn locate(key: &RegKey, user_sid: Option<&str>) -> (winreg::RegKey, String) {
        match key.hive {
            Hive::LocalMachine => (winreg::RegKey::predef(HKEY_LOCAL_MACHINE), key.path.clone()),
            Hive::CurrentUser => match crate::sys::session::user_hive_path(user_sid, &key.path) {
                Some(p) => (winreg::RegKey::predef(winreg::enums::HKEY_USERS), p),
                None => (winreg::RegKey::predef(HKEY_CURRENT_USER), key.path.clone()),
            },
        }
    }

    fn open(sid: Option<&str>, key: &RegKey, flags: u32) -> SysResult<Option<winreg::RegKey>> {
        let (root, path) = locate(key, sid);
        match root.open_subkey_with_flags(&path, flags | KEY_WOW64_64KEY) {
            Ok(k) => Ok(Some(k)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SysError::from_io("open key", key.to_string(), &e)),
        }
    }

    fn vtype_code(t: &winreg::enums::RegType) -> u32 {
        // RegType discriminants are the winnt.h codes.
        t.clone() as u32
    }

    fn to_winreg(value: &RegValue) -> SysResult<winreg::RegValue<'static>> {
        use winreg::enums::RegType::*;
        let (code, bytes) = value.to_raw();
        let vtype = [
            REG_NONE,
            REG_SZ,
            REG_EXPAND_SZ,
            REG_BINARY,
            REG_DWORD,
            REG_DWORD_BIG_ENDIAN,
            REG_LINK,
            REG_MULTI_SZ,
            REG_RESOURCE_LIST,
            REG_FULL_RESOURCE_DESCRIPTOR,
            REG_RESOURCE_REQUIREMENTS_LIST,
            REG_QWORD,
        ]
        .into_iter()
        .find(|t| vtype_code(t) == code)
        .ok_or_else(|| SysError::InvalidData {
            target: "registry value".into(),
            message: format!("unsupported registry type {code}"),
        })?;
        Ok(winreg::RegValue {
            bytes: bytes.into(),
            vtype,
        })
    }

    impl RegistryBackend for NativeRegistry {
        fn get_value(&self, key: &RegKey, name: &str) -> SysResult<Option<RegValue>> {
            let Some(k) = open(self.user_sid.as_deref(), key, KEY_READ)? else {
                return Ok(None);
            };
            match k.get_raw_value(name) {
                Ok(v) => Ok(Some(RegValue::from_raw(vtype_code(&v.vtype), &v.bytes))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(SysError::from_io(
                    "read value",
                    format!("{key}\\{name}"),
                    &e,
                )),
            }
        }

        fn set_value(&self, key: &RegKey, name: &str, value: &RegValue) -> SysResult<()> {
            let (root, path) = locate(key, self.user_sid.as_deref());
            let (k, _) = root
                .create_subkey_with_flags(&path, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY)
                .map_err(|e| SysError::from_io("create key", key.to_string(), &e))?;
            k.set_raw_value(name, &to_winreg(value)?)
                .map_err(|e| SysError::from_io("write value", format!("{key}\\{name}"), &e))
        }

        fn delete_value(&self, key: &RegKey, name: &str) -> SysResult<()> {
            let Some(k) = open(self.user_sid.as_deref(), key, KEY_READ | KEY_WRITE)? else {
                return Ok(());
            };
            match k.delete_value(name) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(SysError::from_io(
                    "delete value",
                    format!("{key}\\{name}"),
                    &e,
                )),
            }
        }

        fn key_exists(&self, key: &RegKey) -> SysResult<bool> {
            Ok(open(self.user_sid.as_deref(), key, KEY_READ)?.is_some())
        }

        fn delete_key_if_empty(&self, key: &RegKey) -> SysResult<bool> {
            let Some(k) = open(self.user_sid.as_deref(), key, KEY_READ)? else {
                return Ok(false);
            };
            let info = k
                .query_info()
                .map_err(|e| SysError::from_io("query key", key.to_string(), &e))?;
            if info.sub_keys > 0 || info.values > 0 {
                return Ok(false);
            }
            drop(k);
            let Some(parent) = key.parent() else {
                return Ok(false);
            };
            let leaf = key
                .path
                .trim_matches('\\')
                .rsplit('\\')
                .next()
                .unwrap_or_default();
            let Some(p) = open(self.user_sid.as_deref(), &parent, KEY_READ | KEY_WRITE)? else {
                return Ok(false);
            };
            p.delete_subkey_with_flags(leaf, KEY_WOW64_64KEY)
                .map(|()| true)
                .map_err(|e| SysError::from_io("delete key", key.to_string(), &e))
        }

        fn list_values(&self, key: &RegKey) -> SysResult<Vec<(String, RegValue)>> {
            let Some(k) = open(self.user_sid.as_deref(), key, KEY_READ)? else {
                return Ok(Vec::new());
            };
            k.enum_values()
                .map(|r| {
                    r.map(|(name, v)| (name, RegValue::from_raw(vtype_code(&v.vtype), &v.bytes)))
                        .map_err(|e| SysError::from_io("enumerate values", key.to_string(), &e))
                })
                .collect()
        }

        fn list_subkeys(&self, key: &RegKey) -> SysResult<Vec<String>> {
            let Some(k) = open(self.user_sid.as_deref(), key, KEY_READ)? else {
                return Ok(Vec::new());
            };
            k.enum_keys()
                .map(|r| r.map_err(|e| SysError::from_io("enumerate keys", key.to_string(), &e)))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_round_trip() {
        let values = [
            RegValue::Dword(0xdead_beef),
            RegValue::Qword(u64::MAX - 1),
            RegValue::String("Merhaba ğüşiöç".into()),
            RegValue::ExpandString("%SystemRoot%\\x".into()),
            RegValue::MultiString(vec!["a".into(), "bç".into()]),
            RegValue::Binary(vec![1, 2, 3]),
            RegValue::Raw {
                vtype: 0,
                bytes: vec![9],
            },
        ];
        for v in values {
            let (t, b) = v.to_raw();
            assert_eq!(RegValue::from_raw(t, &b), v, "{v}");
        }
    }

    #[test]
    fn malformed_data_is_kept_raw() {
        assert_eq!(
            RegValue::from_raw(REG_DWORD, &[1, 2]),
            RegValue::Raw {
                vtype: REG_DWORD,
                bytes: vec![1, 2]
            }
        );
        // REG_SZ without terminating NUL is accepted.
        assert_eq!(
            RegValue::from_raw(REG_SZ, &[b'h', 0, b'i', 0]),
            RegValue::String("hi".into())
        );
    }

    #[test]
    fn keys_compare_case_insensitively() {
        assert_eq!(
            RegKey::hklm("SOFTWARE\\Foo"),
            RegKey::hklm("software\\foo\\")
        );
        assert_ne!(RegKey::hklm("SOFTWARE\\Foo"), RegKey::hkcu("SOFTWARE\\Foo"));
        assert_eq!(RegKey::hklm("A\\B\\C").parent(), Some(RegKey::hklm("A\\B")));
        assert_eq!(RegKey::hklm("A").parent(), None);
    }

    #[test]
    fn serialized_form_is_stable() {
        let json = serde_json::to_string(&RegValue::Dword(1)).unwrap();
        assert_eq!(json, r#"{"type":"REG_DWORD","data":1}"#);
    }
}
