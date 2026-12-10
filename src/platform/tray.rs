//! System tray icon and the popup menu - the app's entire UI.

use std::ffi::c_void;
use std::ptr;

use snowfall::render::sprites::Sprites;
use snowfall::render::{rgba, Canvas};
use snowfall::settings::Settings;
use snowfall::sim::WeatherMode;

use super::wide;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, ICONINFO, MF_CHECKED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

pub const TRAY_CALLBACK: u32 = WM_APP + 1;

const ID_MODE_BASE: u32 = 100;
const ID_INT_BASE: u32 = 200;
const ID_PAUSE: u32 = 300;
const ID_AUTOSTART: u32 = 301;
const ID_QUIT: u32 = 302;
const ID_SETTINGS: u32 = 303;

/// Intensities offered in the tray "Amount" submenu.
pub const INTENSITIES: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrayCommand {
    Mode(WeatherMode),
    Intensity(f32),
    TogglePause,
    ToggleAutostart,
    OpenSettings,
    Quit,
}

/// Owns the tray icon (and regenerates it when the weather changes).
pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    mode: WeatherMode,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, mode: WeatherMode, sprites: &Sprites) -> Option<Self> {
        let icon = make_icon(mode, sprites)?;
        let mut tray = Self {
            hwnd,
            icon,
            mode,
            added: false,
        };
        tray.notify(NIM_ADD);
        Some(tray)
    }

    /// (Re-)add the icon after Explorer restarted (`TaskbarCreated`).
    pub fn readd(&mut self) {
        self.added = false;
        self.notify(NIM_ADD);
    }

    pub fn set_mode(&mut self, mode: WeatherMode, sprites: &Sprites) {
        if mode == self.mode {
            return;
        }
        // Only commit the mode once the new icon actually exists, so a failed
        // generation can never leave the icon permanently out of sync.
        let Some(icon) = make_icon(mode, sprites) else {
            return;
        };
        let old = std::mem::replace(&mut self.icon, icon);
        self.mode = mode;
        self.notify(NIM_MODIFY);
        if !old.is_null() {
            unsafe { DestroyIcon(old) };
        }
    }

    fn notify(&mut self, message: u32) {
        let ok = unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = TRAY_CALLBACK;
            nid.hIcon = self.icon;
            let tip = wide(&format!(
                "Snowfall - {} (Ctrl+Alt+S pause, Ctrl+Shift+F enable, Ctrl+Alt+D quit)",
                self.mode.label()
            ));
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);
            Shell_NotifyIconW(message, &nid) != 0
        };
        match message {
            NIM_ADD => self.added = ok,
            NIM_DELETE => self.added = false,
            _ => {}
        }
    }

    /// Show the context menu at the cursor and translate the choice.
    pub fn show_menu(&self, s: &Settings) -> Option<TrayCommand> {
        unsafe {
            let menu: HMENU = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let check = |on: bool| {
                if on {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };

            for (i, m) in WeatherMode::ALL.iter().enumerate() {
                let label = wide(m.label());
                AppendMenuW(
                    menu,
                    check(s.mode == *m),
                    (ID_MODE_BASE + i as u32) as usize,
                    label.as_ptr(),
                );
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

            let sub: HMENU = CreatePopupMenu();
            for (i, &val) in INTENSITIES.iter().enumerate() {
                let label = wide(&format!("{}%", (val * 100.0) as i32));
                AppendMenuW(
                    sub,
                    check((s.intensity - val).abs() < 0.01),
                    (ID_INT_BASE + i as u32) as usize,
                    label.as_ptr(),
                );
            }
            let amount = wide("Amount");
            AppendMenuW(menu, MF_POPUP, sub as usize, amount.as_ptr());

            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            let pause = wide("Paused");
            AppendMenuW(menu, check(s.paused), ID_PAUSE as usize, pause.as_ptr());
            let settings = wide("Settings...");
            AppendMenuW(menu, MF_STRING, ID_SETTINGS as usize, settings.as_ptr());
            let autostart = wide("Start with Windows");
            AppendMenuW(
                menu,
                check(s.autostart),
                ID_AUTOSTART as usize,
                autostart.as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            let quit = wide("Quit");
            AppendMenuW(menu, MF_STRING, ID_QUIT as usize, quit.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                ptr::null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            // The parent menu owns the submenu; DestroyMenu(menu) frees both.
            DestroyMenu(menu);

            let id = cmd as u32;
            if (ID_MODE_BASE..ID_MODE_BASE + WeatherMode::ALL.len() as u32).contains(&id) {
                return Some(TrayCommand::Mode(
                    WeatherMode::ALL[(id - ID_MODE_BASE) as usize],
                ));
            }
            if (ID_INT_BASE..ID_INT_BASE + INTENSITIES.len() as u32).contains(&id) {
                return Some(TrayCommand::Intensity(
                    INTENSITIES[(id - ID_INT_BASE) as usize],
                ));
            }
            match id {
                ID_PAUSE => Some(TrayCommand::TogglePause),
                ID_AUTOSTART => Some(TrayCommand::ToggleAutostart),
                ID_SETTINGS => Some(TrayCommand::OpenSettings),
                ID_QUIT => Some(TrayCommand::Quit),
                _ => None,
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            self.notify(NIM_DELETE);
        }
        if !self.icon.is_null() {
            unsafe { DestroyIcon(self.icon) };
        }
    }
}

// ---------------------------------------------------------------------------
// Icon generation
// ---------------------------------------------------------------------------

const ICON_SIZE: i32 = 32;

fn make_icon(mode: WeatherMode, sprites: &Sprites) -> Option<HICON> {
    let n = ICON_SIZE as usize;
    let mut buf = vec![0u32; n * n];
    {
        let mut canvas = Canvas::new(n, n, &mut buf);
        draw_glyph(&mut canvas, mode, sprites);
    }

    unsafe {
        let screen: HDC = GetDC(ptr::null_mut());
        let mem: HDC = CreateCompatibleDC(screen);

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = ICON_SIZE;
        bmi.bmiHeader.biHeight = -ICON_SIZE;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = ptr::null_mut();
        let color: HBITMAP =
            CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if color.is_null() || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(ptr::null_mut(), screen);
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u32, n * n);
        for (d, s) in dst.iter_mut().zip(buf.iter()) {
            *d = unpremultiply(*s);
        }

        // Empty 1bpp mask: the alpha channel does the shaping.
        let mask_bytes = vec![0u8; (ICON_SIZE * ICON_SIZE / 8) as usize];
        let mask: HBITMAP = CreateBitmap(
            ICON_SIZE,
            ICON_SIZE,
            1,
            1,
            mask_bytes.as_ptr() as *const c_void,
        );

        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);

        DeleteObject(color as HGDIOBJ);
        DeleteObject(mask as HGDIOBJ);
        DeleteDC(mem);
        ReleaseDC(ptr::null_mut(), screen);
        Some(icon)
    }
}

/// Windows icons expect straight (non-premultiplied) alpha.
fn unpremultiply(c: u32) -> u32 {
    let a = c >> 24;
    if a == 0 {
        return 0;
    }
    let un = |v: u32| ((v * 255 + a / 2) / a).min(255);
    let b = un(c & 0xFF);
    let g = un((c >> 8) & 0xFF);
    let r = un((c >> 16) & 0xFF);
    b | (g << 8) | (r << 16) | (a << 24)
}

fn draw_glyph(canvas: &mut Canvas, mode: WeatherMode, sprites: &Sprites) {
    let cx = ICON_SIZE as f32 / 2.0;
    let cy = ICON_SIZE as f32 / 2.0;
    match mode {
        WeatherMode::Snow => {
            canvas.blit_rot(&sprites.snow_crystal, cx, cy, 0.8, 1.0, 0.0, 1.0, false);
        }
        WeatherMode::Rain => {
            // Teardrop: circle plus a tapering cone.
            let color = rgba(160, 210, 255, 240);
            for y in 4..28 {
                let t = ((y - 4) as f32 / 24.0).clamp(0.0, 1.0);
                let half = 1.0 + t * 6.5;
                let top = 20.0f32;
                let yy = y as f32;
                let d = if yy < top {
                    half
                } else {
                    let dy = (yy - top) / 7.0;
                    (half * half * (1.0 - dy * dy)).max(0.0).sqrt()
                };
                for x in (cx - d) as i32..=(cx + d) as i32 {
                    canvas.blend(x, y, color);
                }
            }
            canvas.blend(cx as i32 - 2, 20, rgba(255, 255, 255, 200));
        }
        WeatherMode::Leaves => {
            canvas.blit_rot(&sprites.leaf[2], cx, cy, 0.85, 1.0, -0.5, 1.0, false);
        }
        WeatherMode::Sakura => {
            canvas.blit_rot(&sprites.petal[0], cx, cy, 1.05, 1.0, 0.3, 1.0, false);
        }
        WeatherMode::Fireworks => {
            for arm in 0..8 {
                let a = arm as f32 * std::f32::consts::TAU / 8.0;
                let len = if arm % 2 == 0 { 12.0 } else { 8.0 };
                canvas.line(
                    cx,
                    cy,
                    cx + a.cos() * len,
                    cy + a.sin() * len,
                    rgba(255, 214, 130, 230),
                );
            }
            canvas.blit_rot(&sprites.glow[1], cx, cy, 0.55, 1.0, 0.0, 1.0, true);
        }
    }
}
