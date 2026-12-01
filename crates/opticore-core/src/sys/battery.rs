//! AC/battery status (GetSystemPowerStatus).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerSource {
    /// A system battery is present (laptops, tablets; some desktops with a
    /// USB UPS also report one).
    pub has_battery: bool,
    /// `None` if Windows does not know.
    pub on_ac: Option<bool>,
    pub battery_percent: Option<u8>,
}

impl PowerSource {
    /// Interprets the raw SYSTEM_POWER_STATUS fields.
    pub fn from_raw(ac_line_status: u8, battery_flag: u8, battery_percent: u8) -> Self {
        // BatteryFlag: 128 = no system battery, 255 = unknown status.
        let has_battery = battery_flag != 128 && battery_flag != 255;
        Self {
            has_battery,
            on_ac: match ac_line_status {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            battery_percent: (has_battery && battery_percent <= 100).then_some(battery_percent),
        }
    }

    pub fn on_battery(&self) -> bool {
        self.has_battery && self.on_ac == Some(false)
    }
}

#[cfg(windows)]
pub fn power_source() -> Option<PowerSource> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: `s` is a valid, writable SYSTEM_POWER_STATUS.
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    Some(PowerSource::from_raw(
        s.ACLineStatus,
        s.BatteryFlag,
        s.BatteryLifePercent,
    ))
}

#[cfg(not(windows))]
pub fn power_source() -> Option<PowerSource> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_mapping() {
        let desktop = PowerSource::from_raw(1, 128, 255);
        assert!(!desktop.has_battery);
        assert_eq!(desktop.battery_percent, None);
        let laptop_on_battery = PowerSource::from_raw(0, 0, 57);
        assert!(laptop_on_battery.on_battery());
        assert_eq!(laptop_on_battery.battery_percent, Some(57));
        let unknown = PowerSource::from_raw(255, 255, 255);
        assert!(!unknown.has_battery);
        assert_eq!(unknown.on_ac, None);
    }
}
