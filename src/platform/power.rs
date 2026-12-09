//! Politeness: detect fullscreen apps, battery power and locked sessions so
//! the overlay can pause and get out of the way.

use windows_sys::Win32::Foundation::{BOOL, HANDLE, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GWL_STYLE, WS_MAXIMIZE,
};

/// True when a fullscreen game / presentation owns the foreground.
///
/// `QUNS_BUSY` alone is not trustworthy (remote sessions, screensavers and
/// odd shells report it), so a "busy" state is confirmed against the real
/// foreground window: its DWM visible bounds must cover an entire monitor.
/// A merely maximised window is rejected (its bounds stop at the taskbar, and
/// it carries `WS_MAXIMIZE`).
pub fn is_fullscreen_foreground() -> bool {
    let mut state = 0i32; // QUERY_USER_NOTIFICATION_STATE
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    if hr != 0 {
        return false;
    }
    if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
        return true;
    }
    if state != QUNS_BUSY {
        return false;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        if GetWindowLongPtrW(fg, GWL_STYLE) & WS_MAXIMIZE as isize != 0 {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        let hr = DwmGetWindowAttribute(
            fg,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );
        if hr != 0 && GetWindowRect(fg, &mut r) == 0 {
            return false;
        }
        let rect = snowfall::sim::Rect::new(r.left, r.top, r.right, r.bottom);
        // Allow a couple of pixels of rounding, require full monitor coverage.
        super::monitors::enumerate().iter().any(|m| {
            rect.left <= m.rect.left + 2
                && rect.top <= m.rect.top + 2
                && rect.right >= m.rect.right - 2
                && rect.bottom >= m.rect.bottom - 2
        })
    }
}

/// True when the session's input desktop is unavailable (locked / secure desktop).
pub fn is_session_locked() -> bool {
    unsafe {
        let desktop: HANDLE = OpenInputDesktop(0, 0, 0x0001); // DESKTOP_READOBJECTS
        if desktop.is_null() {
            return true;
        }
        CloseDesktop(desktop);
        false
    }
}

/// True when running on battery (no AC power).
pub fn is_on_battery() -> bool {
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    let ok: BOOL = unsafe { GetSystemPowerStatus(&mut status) };
    ok != 0 && status.ACLineStatus == 0
}

/// Should the overlay stop simulating right now?
pub fn should_pause(pause_on_fullscreen: bool, pause_on_battery: bool) -> (bool, &'static str) {
    if pause_on_fullscreen && is_fullscreen_foreground() {
        return (true, "fullscreen app");
    }
    if is_session_locked() {
        return (true, "session locked");
    }
    if pause_on_battery && is_on_battery() {
        return (true, "battery power");
    }
    (false, "")
}
