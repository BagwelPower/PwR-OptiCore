//! User interface settings via `SystemParametersInfoW`.
//!
//! Using the documented API (instead of writing `UserPreferencesMask` and
//! friends directly) applies the change immediately and lets Windows update
//! the user profile itself (`SPIF_UPDATEINIFILE | SPIF_SENDCHANGE`).

use serde::{Deserialize, Serialize};

use super::error::SysResult;

/// On/off visual effects, as listed in System Properties → Performance
/// Options → Visual Effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiEffect {
    /// "Animate controls and elements inside windows"; also the
    /// "Animation effects" switch in Settings (SPI_SETCLIENTAREAANIMATION).
    ClientAreaAnimation,
    /// "Animate windows when minimising and maximising" (SPI_SETANIMATION).
    MinimizeAnimation,
    /// "Fade or slide menus into view" (SPI_SETMENUANIMATION).
    MenuAnimation,
    /// "Fade out menu items after clicking" (SPI_SETSELECTIONFADE).
    SelectionFade,
    /// Menu fade instead of slide (SPI_SETMENUFADE).
    MenuFade,
    /// "Slide open combo boxes" (SPI_SETCOMBOBOXANIMATION).
    ComboBoxAnimation,
    /// "Smooth-scroll list boxes" (SPI_SETLISTBOXSMOOTHSCROLLING).
    ListBoxSmoothScrolling,
    /// "Fade or slide ToolTips into view" (SPI_SETTOOLTIPANIMATION).
    TooltipAnimation,
    /// Tooltip fade instead of slide (SPI_SETTOOLTIPFADE).
    TooltipFade,
    /// "Show shadows under mouse pointer" (SPI_SETCURSORSHADOW).
    CursorShadow,
    /// "Show shadows under windows" (SPI_SETDROPSHADOW).
    DropShadow,
    /// "Show window contents while dragging" (SPI_SETDRAGFULLWINDOWS).
    DragFullWindows,
}

pub trait SpiBackend: Send + Sync {
    fn get(&self, effect: UiEffect) -> SysResult<bool>;
    fn set(&self, effect: UiEffect, on: bool) -> SysResult<()>;
}

#[cfg(windows)]
pub use native::NativeSpi;

#[cfg(windows)]
mod native {
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::BOOL;

    use super::*;
    use crate::sys::error::SysError;

    #[derive(Debug, Default)]
    pub struct NativeSpi;

    /// How the "set" action takes its value.
    enum SetStyle {
        /// The BOOL is passed directly in pvParam.
        PvValue,
        /// The BOOL is passed in uiParam.
        UiValue,
        /// ANIMATIONINFO pointer in pvParam.
        Animation,
    }

    fn actions(
        e: UiEffect,
    ) -> (
        SYSTEM_PARAMETERS_INFO_ACTION,
        SYSTEM_PARAMETERS_INFO_ACTION,
        SetStyle,
    ) {
        use SetStyle::*;
        match e {
            UiEffect::ClientAreaAnimation => (
                SPI_GETCLIENTAREAANIMATION,
                SPI_SETCLIENTAREAANIMATION,
                PvValue,
            ),
            UiEffect::MinimizeAnimation => (SPI_GETANIMATION, SPI_SETANIMATION, Animation),
            UiEffect::MenuAnimation => (SPI_GETMENUANIMATION, SPI_SETMENUANIMATION, PvValue),
            UiEffect::SelectionFade => (SPI_GETSELECTIONFADE, SPI_SETSELECTIONFADE, PvValue),
            UiEffect::MenuFade => (SPI_GETMENUFADE, SPI_SETMENUFADE, PvValue),
            UiEffect::ComboBoxAnimation => {
                (SPI_GETCOMBOBOXANIMATION, SPI_SETCOMBOBOXANIMATION, PvValue)
            }
            UiEffect::ListBoxSmoothScrolling => (
                SPI_GETLISTBOXSMOOTHSCROLLING,
                SPI_SETLISTBOXSMOOTHSCROLLING,
                PvValue,
            ),
            UiEffect::TooltipAnimation => {
                (SPI_GETTOOLTIPANIMATION, SPI_SETTOOLTIPANIMATION, PvValue)
            }
            UiEffect::TooltipFade => (SPI_GETTOOLTIPFADE, SPI_SETTOOLTIPFADE, PvValue),
            UiEffect::CursorShadow => (SPI_GETCURSORSHADOW, SPI_SETCURSORSHADOW, PvValue),
            UiEffect::DropShadow => (SPI_GETDROPSHADOW, SPI_SETDROPSHADOW, PvValue),
            UiEffect::DragFullWindows => (SPI_GETDRAGFULLWINDOWS, SPI_SETDRAGFULLWINDOWS, UiValue),
        }
    }

    impl SpiBackend for NativeSpi {
        fn get(&self, effect: UiEffect) -> SysResult<bool> {
            let (get, _, style) = actions(effect);
            let target = format!("{effect:?}");
            if let SetStyle::Animation = style {
                let mut info = ANIMATIONINFO {
                    cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
                    iMinAnimate: 0,
                };
                // SAFETY: pvParam points to a properly sized ANIMATIONINFO and
                // uiParam carries its size, as SPI_GETANIMATION requires.
                unsafe {
                    SystemParametersInfoW(
                        get,
                        info.cbSize,
                        Some(std::ptr::from_mut(&mut info).cast()),
                        Default::default(),
                    )
                }
                .map_err(|e| SysError::from_win("read UI setting", target, &e))?;
                return Ok(info.iMinAnimate != 0);
            }
            let mut value = BOOL::default();
            // SAFETY: the GET actions write a BOOL to pvParam.
            unsafe {
                SystemParametersInfoW(
                    get,
                    0,
                    Some(std::ptr::from_mut(&mut value).cast()),
                    Default::default(),
                )
            }
            .map_err(|e| SysError::from_win("read UI setting", target, &e))?;
            Ok(value.as_bool())
        }

        fn set(&self, effect: UiEffect, on: bool) -> SysResult<()> {
            let (_, set, style) = actions(effect);
            let target = format!("{effect:?}");
            let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
            let result = match style {
                // SAFETY: these actions read the BOOL value from the pointer
                // argument itself; nothing is dereferenced.
                SetStyle::PvValue => unsafe {
                    SystemParametersInfoW(
                        set,
                        0,
                        Some(usize::from(on) as *mut core::ffi::c_void),
                        flags,
                    )
                },
                // SAFETY: SPI_SETDRAGFULLWINDOWS takes the value in uiParam.
                SetStyle::UiValue => unsafe {
                    SystemParametersInfoW(set, u32::from(on), None, flags)
                },
                SetStyle::Animation => {
                    let mut info = ANIMATIONINFO {
                        cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
                        iMinAnimate: i32::from(on),
                    };
                    // SAFETY: pointer to a valid ANIMATIONINFO, size in uiParam.
                    unsafe {
                        SystemParametersInfoW(
                            set,
                            info.cbSize,
                            Some(std::ptr::from_mut(&mut info).cast()),
                            flags,
                        )
                    }
                }
            };
            result.map_err(|e| SysError::from_win("change UI setting", target, &e))?;
            tracing::info!(?effect, on, "UI setting changed");
            Ok(())
        }
    }
}
