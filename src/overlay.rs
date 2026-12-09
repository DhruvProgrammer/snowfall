//! One layered, click-through, topmost overlay window per monitor.
//!
//! Style stack (from the spec):
//! `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`
//! with `WS_POPUP`, per-pixel alpha pushed through `UpdateLayeredWindow`.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use snowfall::logging::log;
use snowfall::render::sprites::Sprites;
use snowfall::render::{render_world, Canvas};
use snowfall::sim::World;

use crate::platform::monitors::Monitor;
use crate::platform::wide;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, RegisterClassExW,
    SetWindowPos, ShowWindow, UpdateLayeredWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_SETTINGCHANGE, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub const OVERLAY_CLASS: &str = "SnowfallOverlay";

/// Set by the overlay window procedure when the display configuration changes.
pub static REBUILD_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Register the overlay window class once per process.
pub fn register_class(hinstance: HINSTANCE) -> bool {
    unsafe {
        let class_name = wide(OVERLAY_CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(overlay_proc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class_name.as_ptr();
        RegisterClassExW(&wc) != 0
    }
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            REBUILD_REQUESTED.store(true, Ordering::Relaxed);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct OverlayWindow {
    hwnd: HWND,
    monitor: Monitor,
    width: usize,
    height: usize,
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u32,
    present_failed: bool,
}

// The overlay is only ever touched from the main thread.
impl OverlayWindow {
    fn create(hinstance: HINSTANCE, monitor: &Monitor) -> Option<Self> {
        let rect = monitor.rect;
        let width = rect.width().max(1) as usize;
        let height = rect.height().max(1) as usize;
        unsafe {
            let class_name = wide(OVERLAY_CLASS);
            let ex_style = WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                ptr::null(),
                WS_POPUP,
                rect.left,
                rect.top,
                width as i32,
                height as i32,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );

            let screen: HDC = GetDC(ptr::null_mut());
            let mem_dc = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width as i32;
            bmi.bmiHeader.biHeight = -(height as i32); // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            ReleaseDC(ptr::null_mut(), screen);
            if dib.is_null() || bits.is_null() {
                if !dib.is_null() {
                    DeleteObject(dib as _);
                }
                DeleteDC(mem_dc);
                DestroyWindow(hwnd);
                log("WARN", &crate::platform::last_error("CreateDIBSection"));
                return None;
            }
            let old_obj = SelectObject(mem_dc, dib);

            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            log(
                "INFO",
                &format!(
                    "overlay hwnd={:?} rect=({},{},{},{}) exstyle=0x{:X} layered={} transparent={} topmost={} noactivate={}",
                    hwnd,
                    rect.left,
                    rect.top,
                    rect.right,
                    rect.bottom,
                    ex,
                    ex & WS_EX_LAYERED != 0,
                    ex & WS_EX_TRANSPARENT != 0,
                    ex & WS_EX_TOPMOST != 0,
                    ex & WS_EX_NOACTIVATE != 0,
                ),
            );

            Some(Self {
                hwnd,
                monitor: monitor.clone(),
                width,
                height,
                mem_dc,
                dib,
                old_obj,
                bits: bits as *mut u32,
                present_failed: false,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.width * self.height) }
    }

    /// Push the DIB to the layered window.
    fn present(&mut self) -> bool {
        unsafe {
            let screen: HDC = GetDC(ptr::null_mut());
            let dst = POINT {
                x: self.monitor.rect.left,
                y: self.monitor.rect.top,
            };
            let size = SIZE {
                cx: self.width as i32,
                cy: self.height as i32,
            };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                self.hwnd,
                screen,
                &dst,
                &size,
                self.mem_dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(ptr::null_mut(), screen);
            if ok == 0 && !self.present_failed {
                self.present_failed = true;
                log("WARN", &crate::platform::last_error("UpdateLayeredWindow"));
            }
            ok != 0
        }
    }

    fn reassert_topmost(&self) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            DeleteObject(self.dib as _);
            DeleteDC(self.mem_dc);
            DestroyWindow(self.hwnd);
        }
    }
}

/// Owns all per-monitor overlays and paints the world into them.
pub struct OverlayManager {
    windows: Vec<OverlayWindow>,
    dirty: bool,
    /// Time spent rasterising and time spent in UpdateLayeredWindow.
    pub render_seconds: f64,
    pub push_seconds: f64,
}

impl OverlayManager {
    pub fn new(hinstance: HINSTANCE, monitors: &[Monitor]) -> Self {
        let mut mgr = Self {
            windows: Vec::new(),
            dirty: false,
            render_seconds: 0.0,
            push_seconds: 0.0,
        };
        mgr.rebuild(hinstance, monitors);
        mgr
    }

    pub fn rebuild(&mut self, hinstance: HINSTANCE, monitors: &[Monitor]) {
        self.windows.clear();
        for m in monitors {
            if let Some(w) = OverlayWindow::create(hinstance, m) {
                self.windows.push(w);
            }
        }
        self.dirty = false;
    }

    pub fn reassert_topmost(&self) {
        for w in &self.windows {
            w.reassert_topmost();
        }
    }

    /// Hide or show every overlay (used when power policy asks us to get out of
    /// the way of a fullscreen app, lock screen or sleeping display).
    pub fn set_visible(&self, visible: bool) {
        for w in &self.windows {
            unsafe {
                ShowWindow(w.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    /// Render and present every monitor. Skips all work when there is nothing
    /// on screen (after clearing the last frame once).
    pub fn present(&mut self, world: &World, sprites: &Sprites) {
        let has_content = world.live_particles() > 0
            || world.flash > 0.01
            || world
                .surfaces
                .surfaces
                .iter()
                .any(|s| s.heights.iter().any(|&h| h > 0.4));
        if !has_content && !self.dirty {
            return;
        }
        for w in &mut self.windows {
            let monitor_rect = w.monitor.rect;
            let t0 = std::time::Instant::now();
            let mut canvas = Canvas::new(w.width, w.height, w.pixels());
            canvas.clear();
            if has_content {
                render_world(world, monitor_rect, &mut canvas, sprites);
            }
            let t1 = std::time::Instant::now();
            w.present();
            let t2 = std::time::Instant::now();
            self.render_seconds += (t1 - t0).as_secs_f64();
            self.push_seconds += (t2 - t1).as_secs_f64();
        }
        self.dirty = has_content;
    }
}

// The raw DIB pointer is main-thread only; no Send/Sync is needed or provided.
#[allow(dead_code)]
fn _assert_not_send(_p: *mut u32) {}
