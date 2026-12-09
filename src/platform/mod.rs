//! Thin, safe-ish wrappers around the Win32 APIs Snowfall needs.
//!
//! Everything unsafe is contained here: the rest of the app works with plain
//! Rust types. No screen capture, no hooks, no injection - only window
//! rectangles, the cursor position and ordinary shell APIs.

pub mod autostart;
pub mod monitors;
pub mod power;
pub mod tray;
pub mod windows;

/// Null-terminated UTF-16 for the `...W` APIs.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Current cursor position in physical screen pixels.
pub fn cursor_pos() -> Option<(f32, f32)> {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) } != 0 {
        Some((p.x as f32, p.y as f32))
    } else {
        None
    }
}

/// Log a Win32 failure with the last error code.
pub fn last_error(context: &str) -> String {
    let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    format!("{context} failed (Win32 error {code})")
}
