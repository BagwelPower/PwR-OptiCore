//! Native message box, used only when the Slint UI itself cannot be shown
//! (for example a fatal start-up error in a release build, which has no
//! console window).

/// Shows a blocking error message box.
#[cfg(windows)]
pub fn show_error(title: &str, text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::HSTRING;

    let title = HSTRING::from(title);
    let text = HSTRING::from(text);
    // SAFETY: both HSTRINGs are valid NUL-terminated UTF-16 strings that
    // outlive the call; a null owner window is allowed.
    unsafe {
        MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR);
    }
}

/// Development stand-in: prints to stderr.
#[cfg(not(windows))]
pub fn show_error(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}

/// Shows a blocking information message box.
#[cfg(windows)]
pub fn show_info(title: &str, text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    use windows::core::HSTRING;

    let title = HSTRING::from(title);
    let text = HSTRING::from(text);
    // SAFETY: both HSTRINGs are valid NUL-terminated UTF-16 strings that
    // outlive the call; a null owner window is allowed.
    unsafe {
        MessageBoxW(None, &text, &title, MB_OK | MB_ICONINFORMATION);
    }
}

#[cfg(not(windows))]
pub fn show_info(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}
