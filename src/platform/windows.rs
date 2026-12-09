//! Enumerating real top-level windows to build ledges.

use snowfall::sim::{Rect, TrackedWindow};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
    GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// Classes that are part of the shell and must not get their own ledge
/// (the taskbar is handled separately, the desktop is the screen itself).
const SHELL_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "Windows Input Experience",
];

/// Fill `out` with all visible top-level windows in Z order (front-most
/// first), with their true DWM frame bounds. Windows that should not carry a
/// ledge (tool windows, shell windows, our own overlays) are still included so
/// they occlude piles behind them, but with `ledge_eligible = false`.
///
/// The caller owns the buffer, so a steady-state refresh does not allocate.
pub fn tracked_windows(out: &mut Vec<TrackedWindow>) {
    out.clear();
    unsafe {
        EnumWindows(Some(callback), out as *mut Vec<TrackedWindow> as LPARAM);
    }
}

unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = unsafe { &mut *(lparam as *mut Vec<TrackedWindow>) };
    if let Some(w) = inspect(hwnd) {
        out.push(w);
    }
    TRUE
}

fn inspect(hwnd: HWND) -> Option<TrackedWindow> {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }

        // Cloaked windows (other virtual desktops, ghost UWP windows) are invisible.
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if hr == 0 && cloaked != 0 {
            return None;
        }

        // True visible bounds. GetWindowRect includes invisible resize borders.
        let mut r: RECT = std::mem::zeroed();
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );
        if hr != 0 && GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        let rect = Rect::new(r.left, r.top, r.right, r.bottom);
        if rect.is_empty() {
            return None;
        }

        let mut class_buf = [0u16; 128];
        let n = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
        if n <= 0 {
            return None;
        }
        let class = &class_buf[..n as usize];
        if starts_with_ascii(class, "Snowfall") {
            return None;
        }

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let is_tool = ex & WS_EX_TOOLWINDOW as isize != 0 && ex & WS_EX_APPWINDOW as isize == 0;
        let is_shell = SHELL_CLASSES.iter().any(|c| eq_ascii(class, c));
        let eligible = !is_tool && !is_shell;

        Some(TrackedWindow {
            id: hwnd as usize as u64,
            rect,
            ledge_eligible: eligible,
        })
    }
}

/// Fill `out` with the rectangles of the primary and secondary taskbars.
pub fn taskbars(out: &mut Vec<Rect>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW};

    out.clear();
    unsafe {
        let primary_class = super::wide("Shell_TrayWnd");
        let primary = FindWindowW(primary_class.as_ptr(), std::ptr::null());
        if !primary.is_null() {
            if let Some(r) = window_rect(primary) {
                out.push(r);
            }
        }
        let secondary_class = super::wide("Shell_SecondaryTrayWnd");
        let mut next: HWND = std::ptr::null_mut();
        loop {
            next = FindWindowExW(
                std::ptr::null_mut(),
                next,
                secondary_class.as_ptr(),
                std::ptr::null(),
            );
            if next.is_null() {
                break;
            }
            if let Some(r) = window_rect(next) {
                out.push(r);
            }
        }
    }
}

fn window_rect(hwnd: HWND) -> Option<Rect> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut r) } != 0 {
        Some(Rect::new(r.left, r.top, r.right, r.bottom))
    } else {
        None
    }
}

/// Case-sensitive ASCII prefix check against a UTF-16 class name.
fn starts_with_ascii(class: &[u16], name: &str) -> bool {
    class.len() >= name.len() && name.bytes().zip(class).all(|(b, &c)| c == b as u16)
}

/// Case-sensitive ASCII equality check against a UTF-16 class name.
fn eq_ascii(class: &[u16], name: &str) -> bool {
    class.len() == name.len() && starts_with_ascii(class, name)
}
