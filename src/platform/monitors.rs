//! Monitor enumeration (physical pixels, per-monitor DPI aware).

use snowfall::sim::Rect;
use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub rect: Rect,
    pub work: Rect,
    pub primary: bool,
    pub name: String,
}

fn rect_from(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// Enumerate all monitors, sorted deterministically (primary first, then by
/// position). Always returns at least one fallback monitor.
pub fn enumerate() -> Vec<Monitor> {
    let mut out: Vec<Monitor> = Vec::new();

    unsafe extern "system" fn callback(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let out = unsafe { &mut *(data as *mut Vec<Monitor>) };
        let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hmon, &mut info as *mut MONITORINFOEXW as *mut _) } == 0 {
            return TRUE;
        }
        let name_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        out.push(Monitor {
            rect: rect_from(info.monitorInfo.rcMonitor),
            work: rect_from(info.monitorInfo.rcWork),
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            name: String::from_utf16_lossy(&info.szDevice[..name_len]),
        });
        TRUE
    }

    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(callback),
            &mut out as *mut Vec<Monitor> as LPARAM,
        );
    }

    out.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    if out.is_empty() {
        let rect = Rect::new(0, 0, 1920, 1080);
        out.push(Monitor {
            rect,
            work: rect,
            primary: true,
            name: "\\\\.\\DISPLAY1".to_string(),
        });
    }
    out
}

/// Bounding rectangle of all monitors (the virtual desktop).
pub fn virtual_bounds(monitors: &[Monitor]) -> Rect {
    let mut it = monitors.iter().map(|m| m.rect);
    match it.next() {
        Some(first) => it.fold(first, |a, b| a.union(b)),
        None => Rect::new(0, 0, 1920, 1080),
    }
}
