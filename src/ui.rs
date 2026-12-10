//! The settings window - a small custom-drawn Win32 panel in the brand palette.
//!
//! Painting uses the same software canvas as the overlay (rounded cards, slider,
//! pills); text is drawn with GDI on top so it stays crisp at every DPI.
//!
//! Ownership: there is exactly one settings window per process. The full
//! `SettingsWindow` state lives in a thread-local so the window procedure can
//! reach it for painting; the app only keeps the HWND. User intent is queued as
//! [`UiCommand`]s over a channel that the app's main loop drains, so the app
//! remains the single owner of the real settings.

// The thread-local initializer already uses a `const` block; clippy cannot see
// through the Drop type inside the cell and reports a false positive.
#![allow(clippy::missing_const_for_thread_local)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use snowfall::logging::log;
use snowfall::render::sprites::Sprites;
use snowfall::render::{modulate, rgba, Canvas};
use snowfall::settings::Settings;
use snowfall::sim::WeatherMode;

use crate::platform::wide;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, GetDC, InvalidateRect, ReleaseDC, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_CENTER, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HBITMAP, HDC, HFONT, HGDIOBJ, PAINTSTRUCT,
    SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, LoadCursorW, RegisterClassExW,
    SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow, HTCLIENT, IDC_ARROW, IDC_HAND,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNORMAL, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_EX_APPWINDOW, WS_POPUP,
};

const UI_CLASS: &str = "SnowfallSettings";

const WINDOW_W: i32 = 460;
const WINDOW_H: i32 = 520;

// Brand palette (cozy, soft, seasonal - original values).
const BG: (u8, u8, u8) = (15, 23, 48);
const CARD: (u8, u8, u8) = (24, 35, 72);
const CARD_HOVER: (u8, u8, u8) = (33, 47, 94);
const CARD_SELECTED: (u8, u8, u8) = (38, 57, 105);
const BORDER: (u8, u8, u8) = (41, 54, 98);
const TEXT: (u8, u8, u8) = (242, 246, 255);
const MUTED: (u8, u8, u8) = (154, 168, 199);
const ACCENT: (u8, u8, u8) = (191, 227, 255);
const AMBER: (u8, u8, u8) = (255, 196, 107);
const TRACK_OFF: (u8, u8, u8) = (42, 53, 96);

/// What the window asks the app to do. The app owns the real settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiCommand {
    Mode(WeatherMode),
    Intensity(f32),
    TogglePause,
    ToggleAutostart,
    ToggleFullscreen,
    ToggleBattery,
    Fps(u32),
    OpenRepo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Element {
    Mode(WeatherMode),
    Slider,
    Fps30,
    Fps60,
    TogglePause,
    ToggleAutostart,
    ToggleFullscreen,
    ToggleBattery,
    Close,
    Done,
    Repo,
}

struct UiState {
    settings: Settings,
    hover: Option<Element>,
    dragging_slider: bool,
    sender: Sender<UiCommand>,
}

static UI_STATE: OnceLock<Mutex<UiState>> = OnceLock::new();

fn with_state<R>(f: impl FnOnce(&mut UiState) -> R) -> Option<R> {
    let state = UI_STATE.get()?;
    let mut guard = state.lock().ok()?;
    Some(f(&mut guard))
}

/// Update the snapshot the window renders from.
pub fn sync_settings(settings: &Settings) {
    if let Some(state) = UI_STATE.get() {
        if let Ok(mut guard) = state.lock() {
            guard.settings = settings.clone();
        }
    }
}

// ---------------------------------------------------------------------------
// Layout (logical units scaled by DPI)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct R {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl R {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

struct Layout {
    scale: f32,
    w: f32,
    h: f32,
}

impl Layout {
    fn new(hwnd: HWND) -> Self {
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(hwnd, &mut r) };
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        Self {
            scale: if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 },
            w: r.right as f32,
            h: r.bottom as f32,
        }
    }

    fn px(&self, v: f32) -> f32 {
        v * self.scale
    }

    fn chip(&self, i: usize) -> R {
        let pad = self.px(20.0);
        let gap = self.px(8.0);
        let cw = (self.w - pad * 2.0 - gap * 4.0) / 5.0;
        R {
            x: pad + i as f32 * (cw + gap),
            y: self.px(96.0),
            w: cw,
            h: self.px(60.0),
        }
    }

    fn slider(&self) -> R {
        R {
            x: self.px(20.0),
            y: self.px(190.0),
            w: self.w - self.px(40.0),
            h: self.px(28.0),
        }
    }

    fn fps(&self, i: usize) -> R {
        R {
            x: self.px(20.0) + i as f32 * self.px(78.0),
            y: self.px(252.0),
            w: self.px(70.0),
            h: self.px(28.0),
        }
    }

    fn toggle_row(&self, row: usize) -> R {
        R {
            x: self.px(20.0),
            y: self.px(320.0) + row as f32 * self.px(36.0),
            w: self.w - self.px(40.0),
            h: self.px(32.0),
        }
    }

    fn toggle(&self, row: usize) -> R {
        let row = self.toggle_row(row);
        R {
            x: row.x + row.w - self.px(42.0),
            y: row.y + self.px(5.0),
            w: self.px(42.0),
            h: self.px(22.0),
        }
    }

    fn close(&self) -> R {
        R {
            x: self.w - self.px(42.0),
            y: self.px(20.0),
            w: self.px(22.0),
            h: self.px(22.0),
        }
    }

    fn done(&self) -> R {
        R {
            x: self.w - self.px(20.0) - self.px(84.0),
            y: self.h - self.px(46.0),
            w: self.px(84.0),
            h: self.px(30.0),
        }
    }

    fn repo(&self) -> R {
        R {
            x: self.px(20.0),
            y: self.h - self.px(46.0),
            w: self.px(260.0),
            h: self.px(30.0),
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Element> {
        for (i, m) in WeatherMode::ALL.iter().enumerate() {
            if self.chip(i).contains(x, y) {
                return Some(Element::Mode(*m));
            }
        }
        let slider = self.slider();
        let expanded = R {
            y: slider.y - self.px(8.0),
            h: slider.h + self.px(16.0),
            ..slider
        };
        if expanded.contains(x, y) {
            return Some(Element::Slider);
        }
        if self.fps(0).contains(x, y) {
            return Some(Element::Fps30);
        }
        if self.fps(1).contains(x, y) {
            return Some(Element::Fps60);
        }
        let rows = [
            Element::TogglePause,
            Element::ToggleAutostart,
            Element::ToggleFullscreen,
            Element::ToggleBattery,
        ];
        for (row, element) in rows.iter().enumerate() {
            if self.toggle_row(row).contains(x, y) {
                return Some(*element);
            }
        }
        if self.close().contains(x, y) {
            return Some(Element::Close);
        }
        if self.done().contains(x, y) {
            return Some(Element::Done);
        }
        if self.repo().contains(x, y) {
            return Some(Element::Repo);
        }
        None
    }

    fn slider_value(&self, x: f32) -> f32 {
        let r = self.slider();
        let t = ((x - r.x) / r.w).clamp(0.0, 1.0);
        ((0.1 + t * 1.9) * 20.0).round() / 20.0
    }
}

// ---------------------------------------------------------------------------
// Fonts and text
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum FontId {
    Title,
    Subtitle,
    Body,
    Bold,
    Small,
    Section,
}

struct Fonts {
    title: HFONT,
    subtitle: HFONT,
    body: HFONT,
    bold: HFONT,
    small: HFONT,
    section: HFONT,
}

impl Fonts {
    fn new(scale: f32) -> Option<Self> {
        let make = |size: f32, weight: i32| -> HFONT {
            let em = -(size * scale).round() as i32;
            let face = wide("Segoe UI");
            unsafe {
                CreateFontW(
                    em,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    1, // DEFAULT_CHARSET
                    0,
                    0,
                    5, // CLEARTYPE_QUALITY
                    0,
                    face.as_ptr(),
                )
            }
        };
        let fonts = Self {
            title: make(19.0, 600),
            subtitle: make(11.5, 400),
            body: make(12.5, 400),
            bold: make(12.5, 600),
            small: make(10.5, 400),
            section: make(10.5, 600),
        };
        let all = [
            fonts.title,
            fonts.subtitle,
            fonts.body,
            fonts.bold,
            fonts.small,
            fonts.section,
        ];
        if all.iter().any(|f| f.is_null()) {
            return None;
        }
        Some(fonts)
    }

    fn get(&self, id: FontId) -> HFONT {
        match id {
            FontId::Title => self.title,
            FontId::Subtitle => self.subtitle,
            FontId::Body => self.body,
            FontId::Bold => self.bold,
            FontId::Small => self.small,
            FontId::Section => self.section,
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [
            self.title,
            self.subtitle,
            self.body,
            self.bold,
            self.small,
            self.section,
        ] {
            if !f.is_null() {
                unsafe { DeleteObject(f as _) };
            }
        }
    }
}

struct TextDraw {
    text: String,
    rect: R,
    font: FontId,
    color: (u8, u8, u8),
    center: bool,
    right: bool,
}

// ---------------------------------------------------------------------------
// The window state
// ---------------------------------------------------------------------------

struct SettingsWindow {
    hwnd: HWND,
    fonts: Option<Fonts>,
    mem_dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    buf_w: usize,
    buf_h: usize,
    sprites: Sprites,
}

thread_local! {
    static UI_WINDOW: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
}

fn with_window<R>(f: impl FnOnce(&mut SettingsWindow) -> R) -> Option<R> {
    UI_WINDOW.with(|cell| {
        let mut borrow = cell.borrow_mut();
        borrow.as_mut().map(f)
    })
}

/// Create the window (or return the existing one). Hidden until [`show`].
pub fn create(
    hinstance: *mut c_void,
    sender: Sender<UiCommand>,
    settings: &Settings,
) -> Option<HWND> {
    if let Some(hwnd) = hwnd() {
        sync_settings(settings);
        return Some(hwnd);
    }
    let _ = UI_STATE.set(Mutex::new(UiState {
        settings: settings.clone(),
        hover: None,
        dragging_slider: false,
        sender,
    }));

    unsafe {
        let class = wide(UI_CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(ui_proc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            wide("Snowfall Settings").as_ptr(),
            WS_POPUP,
            0,
            0,
            WINDOW_W,
            WINDOW_H,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        // Size for the monitor the window actually opened on (per-monitor DPI),
        // then centre it on the work area.
        let dpi = {
            let d = GetDpiForWindow(hwnd);
            if d == 0 {
                96
            } else {
                d
            }
        };
        let scale = dpi as f32 / 96.0;
        let w = (WINDOW_W as f32 * scale) as i32;
        let h = (WINDOW_H as f32 * scale) as i32;
        let (x, y) = centered_origin(w, h);
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        log(
            "INFO",
            &format!("settings window dpi={dpi} scale={scale:.2} size={w}x{h}"),
        );
        // Rounded corners on Windows 11; ignored elsewhere.
        let round: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &round as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );

        let window = SettingsWindow {
            hwnd,
            fonts: Fonts::new(scale),
            mem_dc: ptr::null_mut(),
            dib: ptr::null_mut(),
            old: ptr::null_mut(),
            bits: ptr::null_mut(),
            buf_w: 0,
            buf_h: 0,
            sprites: Sprites::new(),
        };
        UI_WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
        Some(hwnd)
    }
}

/// The window handle, if it has been created.
pub fn hwnd() -> Option<HWND> {
    UI_WINDOW.with(|cell| cell.borrow().as_ref().map(|w| w.hwnd))
}

/// Show, focus and refresh with the current settings.
pub fn show(settings: &Settings) -> Option<HWND> {
    let hwnd = hwnd()?;
    sync_settings(settings);
    unsafe {
        InvalidateRect(hwnd, ptr::null(), 0);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
    Some(hwnd)
}

impl SettingsWindow {
    fn ensure_buffer(&mut self, w: usize, h: usize) -> bool {
        if self.buf_w == w && self.buf_h == h && !self.dib.is_null() {
            return true;
        }
        unsafe {
            if !self.dib.is_null() {
                SelectObject(self.mem_dc, self.old);
                DeleteObject(self.dib as _);
                self.dib = ptr::null_mut();
            }
            if self.mem_dc.is_null() {
                let screen = GetDC(ptr::null_mut());
                self.mem_dc = CreateCompatibleDC(screen);
                ReleaseDC(ptr::null_mut(), screen);
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = ptr::null_mut();
            self.dib = CreateDIBSection(
                self.mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if self.dib.is_null() || bits.is_null() {
                return false;
            }
            self.old = SelectObject(self.mem_dc, self.dib);
            self.bits = bits as *mut u32;
            self.buf_w = w;
            self.buf_h = h;
            true
        }
    }

    fn paint(&mut self, hdc: HDC) {
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rect) };
        let w = rect.right.max(0) as usize;
        let h = rect.bottom.max(0) as usize;
        if w == 0 || h == 0 || !self.ensure_buffer(w, h) {
            return;
        }
        let layout = Layout::new(self.hwnd);
        let settings = with_state(|s| s.settings.clone()).unwrap_or_default();
        let hover = with_state(|s| s.hover).unwrap_or(None);
        let mut texts: Vec<TextDraw> = Vec::new();

        {
            let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, w * h) };
            let mut c = Canvas::new(w, h, pixels);
            c.clear();
            c.fill_rect(0, 0, w as i32, h as i32, rgba(BG.0, BG.1, BG.2, 255));

            // ---- Header -------------------------------------------------
            let logo = layout.px(26.0);
            c.blit_rot(
                &self.sprites.snow_crystal,
                layout.px(20.0) + logo / 2.0,
                layout.px(32.0),
                logo / 40.0,
                1.0,
                0.0,
                1.0,
                false,
            );
            texts.push(TextDraw {
                text: "Snowfall".into(),
                rect: R {
                    x: layout.px(52.0),
                    y: layout.px(14.0),
                    w: layout.px(200.0),
                    h: layout.px(24.0),
                },
                font: FontId::Title,
                color: TEXT,
                center: false,
                right: false,
            });
            texts.push(TextDraw {
                text: "Seasonal weather for your desktop".into(),
                rect: R {
                    x: layout.px(52.0),
                    y: layout.px(36.0),
                    w: layout.px(260.0),
                    h: layout.px(16.0),
                },
                font: FontId::Subtitle,
                color: MUTED,
                center: false,
                right: false,
            });
            let close = layout.close();
            let close_color = if hover == Some(Element::Close) {
                ACCENT
            } else {
                MUTED
            };
            let close_rgba = rgba(close_color.0, close_color.1, close_color.2, 255);
            c.line(
                close.x + 6.0,
                close.y + 6.0,
                close.x + close.w - 6.0,
                close.y + close.h - 6.0,
                close_rgba,
            );
            c.line(
                close.x + close.w - 6.0,
                close.y + 6.0,
                close.x + 6.0,
                close.y + close.h - 6.0,
                close_rgba,
            );
            c.fill_rect(
                0,
                layout.px(64.0) as i32,
                w as i32,
                (layout.px(64.0) + 1.0) as i32,
                rgba(BORDER.0, BORDER.1, BORDER.2, 255),
            );

            // ---- Weather mode -------------------------------------------
            section_label(&mut texts, &layout, "WEATHER", 78.0);
            for (i, mode) in WeatherMode::ALL.iter().enumerate() {
                let r = layout.chip(i);
                let selected = settings.mode == *mode;
                let hovered = hover == Some(Element::Mode(*mode));
                let fill = if selected {
                    CARD_SELECTED
                } else if hovered {
                    CARD_HOVER
                } else {
                    CARD
                };
                fill_round_rect(
                    &mut c,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    layout.px(10.0),
                    rgba(fill.0, fill.1, fill.2, 255),
                );
                if selected {
                    stroke_round_rect(
                        &mut c,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        layout.px(10.0),
                        rgba(ACCENT.0, ACCENT.1, ACCENT.2, 200),
                    );
                }
                draw_mode_glyph(&mut c, &self.sprites, *mode, r, layout.px(1.0));
                texts.push(TextDraw {
                    text: mode.label().into(),
                    rect: R {
                        x: r.x,
                        y: r.y + r.h - layout.px(20.0),
                        w: r.w,
                        h: layout.px(14.0),
                    },
                    font: FontId::Small,
                    color: if selected { TEXT } else { MUTED },
                    center: true,
                    right: false,
                });
            }

            // ---- Amount slider ------------------------------------------
            section_label(&mut texts, &layout, "AMOUNT", 168.0);
            texts.push(TextDraw {
                text: format!("{}%", (settings.intensity * 100.0).round() as i32),
                rect: R {
                    x: layout.px(20.0),
                    y: layout.px(162.0),
                    w: layout.w - layout.px(40.0),
                    h: layout.px(18.0),
                },
                font: FontId::Bold,
                color: ACCENT,
                center: false,
                right: true,
            });
            let slider = layout.slider();
            let track_y = slider.y + slider.h / 2.0;
            let track_h = layout.px(6.0);
            fill_round_rect(
                &mut c,
                slider.x,
                track_y - track_h / 2.0,
                slider.w,
                track_h,
                track_h / 2.0,
                rgba(TRACK_OFF.0, TRACK_OFF.1, TRACK_OFF.2, 255),
            );
            let t = ((settings.intensity - 0.1) / 1.9).clamp(0.0, 1.0);
            let filled = slider.w * t;
            fill_round_rect(
                &mut c,
                slider.x,
                track_y - track_h / 2.0,
                filled.max(track_h),
                track_h,
                track_h / 2.0,
                rgba(ACCENT.0, ACCENT.1, ACCENT.2, 255),
            );
            let knob_x = slider.x + filled;
            fill_circle(
                &mut c,
                knob_x,
                track_y,
                layout.px(8.0),
                rgba(255, 255, 255, 255),
            );
            fill_circle(
                &mut c,
                knob_x,
                track_y,
                layout.px(4.0),
                rgba(ACCENT.0, ACCENT.1, ACCENT.2, 255),
            );

            // ---- Frame rate ---------------------------------------------
            section_label(&mut texts, &layout, "FRAME RATE", 230.0);
            for (i, fps) in [30u32, 60].iter().enumerate() {
                let r = layout.fps(i);
                let selected = settings.fps == *fps;
                let hovered = hover
                    == Some(if i == 0 {
                        Element::Fps30
                    } else {
                        Element::Fps60
                    });
                let fill = if selected {
                    CARD_SELECTED
                } else if hovered {
                    CARD_HOVER
                } else {
                    CARD
                };
                fill_round_rect(
                    &mut c,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    layout.px(8.0),
                    rgba(fill.0, fill.1, fill.2, 255),
                );
                if selected {
                    stroke_round_rect(
                        &mut c,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        layout.px(8.0),
                        rgba(ACCENT.0, ACCENT.1, ACCENT.2, 160),
                    );
                }
                texts.push(TextDraw {
                    text: format!("{fps} fps"),
                    rect: r,
                    font: FontId::Body,
                    color: if selected { TEXT } else { MUTED },
                    center: true,
                    right: false,
                });
            }

            // ---- Behavior toggles ---------------------------------------
            section_label(&mut texts, &layout, "BEHAVIOR", 300.0);
            let rows: [(&str, bool); 4] = [
                ("Paused", settings.paused),
                ("Start with Windows", settings.autostart),
                ("Pause on fullscreen apps", settings.pause_on_fullscreen),
                ("Pause on battery", settings.pause_on_battery),
            ];
            let elements = [
                Element::TogglePause,
                Element::ToggleAutostart,
                Element::ToggleFullscreen,
                Element::ToggleBattery,
            ];
            for (row, (label, value)) in rows.iter().enumerate() {
                let r = layout.toggle_row(row);
                if hover == Some(elements[row]) {
                    fill_round_rect(
                        &mut c,
                        r.x - layout.px(8.0),
                        r.y,
                        r.w + layout.px(16.0),
                        r.h,
                        layout.px(8.0),
                        rgba(CARD_HOVER.0, CARD_HOVER.1, CARD_HOVER.2, 120),
                    );
                }
                texts.push(TextDraw {
                    text: (*label).into(),
                    rect: R {
                        x: r.x,
                        y: r.y,
                        w: r.w - layout.px(56.0),
                        h: r.h,
                    },
                    font: FontId::Body,
                    color: TEXT,
                    center: false,
                    right: false,
                });
                let pill = layout.toggle(row);
                let track = if *value { ACCENT } else { TRACK_OFF };
                fill_round_rect(
                    &mut c,
                    pill.x,
                    pill.y,
                    pill.w,
                    pill.h,
                    pill.h / 2.0,
                    rgba(track.0, track.1, track.2, 255),
                );
                let knob_r = pill.h / 2.0 - layout.px(3.0);
                let knob_x = if *value {
                    pill.x + pill.w - knob_r - layout.px(3.0)
                } else {
                    pill.x + knob_r + layout.px(3.0)
                };
                fill_circle(
                    &mut c,
                    knob_x,
                    pill.y + pill.h / 2.0,
                    knob_r,
                    if *value {
                        rgba(BG.0, BG.1, BG.2, 255)
                    } else {
                        rgba(MUTED.0, MUTED.1, MUTED.2, 255)
                    },
                );
            }

            // ---- Footer --------------------------------------------------
            let done = layout.done();
            let done_hover = hover == Some(Element::Done);
            fill_round_rect(
                &mut c,
                done.x,
                done.y,
                done.w,
                done.h,
                layout.px(9.0),
                if done_hover {
                    rgba(ACCENT.0, ACCENT.1, ACCENT.2, 255)
                } else {
                    rgba(CARD_SELECTED.0, CARD_SELECTED.1, CARD_SELECTED.2, 255)
                },
            );
            if !done_hover {
                stroke_round_rect(
                    &mut c,
                    done.x,
                    done.y,
                    done.w,
                    done.h,
                    layout.px(9.0),
                    rgba(ACCENT.0, ACCENT.1, ACCENT.2, 170),
                );
            }
            texts.push(TextDraw {
                text: "Done".into(),
                rect: done,
                font: FontId::Bold,
                color: if done_hover { BG } else { ACCENT },
                center: true,
                right: false,
            });
            texts.push(TextDraw {
                text: format!("v{} · MIT · GitHub", env!("CARGO_PKG_VERSION")),
                rect: layout.repo(),
                font: FontId::Small,
                color: if hover == Some(Element::Repo) {
                    ACCENT
                } else {
                    MUTED
                },
                center: false,
                right: false,
            });
        }

        unsafe { BitBlt(hdc, 0, 0, w as i32, h as i32, self.mem_dc, 0, 0, SRCCOPY) };

        if let Some(fonts) = &self.fonts {
            for t in &texts {
                draw_text(hdc, fonts, t);
            }
        }
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_null() {
                SelectObject(self.mem_dc, self.old);
                DeleteObject(self.dib as _);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

fn draw_text(hdc: HDC, fonts: &Fonts, t: &TextDraw) {
    unsafe {
        let old = SelectObject(hdc, fonts.get(t.font) as _);
        SetTextColor(
            hdc,
            (t.color.2 as u32) << 16 | (t.color.1 as u32) << 8 | t.color.0 as u32,
        );
        SetBkMode(hdc, TRANSPARENT as i32);
        let mut r = RECT {
            left: t.rect.x as i32,
            top: t.rect.y as i32,
            right: (t.rect.x + t.rect.w) as i32,
            bottom: (t.rect.y + t.rect.h) as i32,
        };
        let mut flags = DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
        if t.center {
            flags = (flags & !DT_LEFT) | DT_CENTER;
        }
        if t.right {
            flags = (flags & !DT_LEFT) | DT_RIGHT;
        }
        let text = wide(&t.text);
        DrawTextW(hdc, text.as_ptr(), -1, &mut r, flags);
        SelectObject(hdc, old);
    }
}

fn section_label(texts: &mut Vec<TextDraw>, layout: &Layout, label: &str, y: f32) {
    texts.push(TextDraw {
        text: label.into(),
        rect: R {
            x: layout.px(20.0),
            y: layout.px(y),
            w: layout.px(200.0),
            h: layout.px(16.0),
        },
        font: FontId::Section,
        color: MUTED,
        center: false,
        right: false,
    });
}

fn draw_mode_glyph(c: &mut Canvas, sprites: &Sprites, mode: WeatherMode, chip: R, scale: f32) {
    let (cx, cy) = chip.center();
    let cy = cy - chip.h * 0.12;
    match mode {
        WeatherMode::Snow => {
            c.blit_rot(
                &sprites.snow_crystal,
                cx,
                cy,
                0.42 * scale,
                1.0,
                0.0,
                1.0,
                false,
            );
        }
        WeatherMode::Rain => {
            let color = rgba(160, 210, 255, 240);
            for dy in -6..7 {
                let t = (dy + 6) as f32 / 12.0;
                let half = (1.0 + t * 3.0) * scale;
                for dx in -(half as i32)..=(half as i32) {
                    c.blend(cx as i32 + dx, cy as i32 + dy, color);
                }
            }
        }
        WeatherMode::Leaves => {
            c.blit_rot(
                &sprites.leaf[2],
                cx,
                cy,
                0.55 * scale,
                1.0,
                -0.5,
                1.0,
                false,
            );
        }
        WeatherMode::Sakura => {
            c.blit_rot(
                &sprites.petal[0],
                cx,
                cy,
                0.62 * scale,
                1.0,
                0.3,
                1.0,
                false,
            );
        }
        WeatherMode::Fireworks => {
            for arm in 0..8 {
                let a = arm as f32 * std::f32::consts::TAU / 8.0;
                let len = if arm % 2 == 0 { 8.0 } else { 5.5 } * scale;
                c.line(
                    cx,
                    cy,
                    cx + a.cos() * len,
                    cy + a.sin() * len,
                    rgba(AMBER.0, AMBER.1, AMBER.2, 230),
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------

fn fill_round_rect(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = (x + w).ceil() as i32;
    let y1 = (y + h).ceil() as i32;
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = (px as f32 + 0.5 - cx).abs() - (w / 2.0 - r);
            let dy = (py as f32 + 0.5 - cy).abs() - (h / 2.0 - r);
            let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let coverage = (0.5 - outside).clamp(0.0, 1.0);
            if coverage > 0.0 {
                c.blend(px, py, modulate(color, coverage));
            }
        }
    }
}

fn stroke_round_rect(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = (x + w).ceil() as i32;
    let y1 = (y + h).ceil() as i32;
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    let thick = 1.5;
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = (px as f32 + 0.5 - cx).abs() - (w / 2.0 - r);
            let dy = (py as f32 + 0.5 - cy).abs() - (h / 2.0 - r);
            let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let coverage = (0.5 - outside.abs() + thick / 2.0).clamp(0.0, 1.0);
            if coverage > 0.0 {
                c.blend(px, py, modulate(color, coverage));
            }
        }
    }
}

fn fill_circle(c: &mut Canvas, cx: f32, cy: f32, r: f32, color: u32) {
    let x0 = (cx - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
            let coverage = (r - d + 0.5).clamp(0.0, 1.0);
            if coverage > 0.0 {
                c.blend(px, py, modulate(color, coverage));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Window procedure
// ---------------------------------------------------------------------------

unsafe extern "system" fn ui_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            with_window(|w| w.paint(hdc));
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_NCHITTEST => {
            let result = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            if result == HTCLIENT as LRESULT {
                // GET_X_LPARAM / GET_Y_LPARAM: sign-extended 16-bit halves.
                let mut pt = POINT {
                    x: (lparam as u16 as i16) as i32,
                    y: ((lparam >> 16) as u16 as i16) as i32,
                };
                unsafe { ScreenToClient(hwnd, &mut pt) };
                let layout = Layout::new(hwnd);
                if pt.y < layout.px(64.0) as i32
                    && !layout.close().contains(pt.x as f32, pt.y as f32)
                {
                    return 2; // HTCAPTION: drag the window by its header
                }
            }
            result
        }
        WM_MOUSEMOVE => {
            let x = (lparam as i32 & 0xFFFF) as f32;
            let y = ((lparam as i32 >> 16) & 0xFFFF) as f32;
            let layout = Layout::new(hwnd);
            let hover = layout.hit(x, y);
            let mut repaint = false;
            with_state(|s| {
                if s.hover != hover {
                    s.hover = hover;
                    repaint = true;
                }
                if s.dragging_slider {
                    let v = layout.slider_value(x);
                    if (s.settings.intensity - v).abs() > 1e-4 {
                        s.settings.intensity = v;
                        let _ = s.sender.send(UiCommand::Intensity(v));
                        repaint = true;
                    }
                }
            });
            if repaint {
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam as i32 & 0xFFFF) as f32;
            let y = ((lparam as i32 >> 16) & 0xFFFF) as f32;
            let layout = Layout::new(hwnd);
            let hit = layout.hit(x, y);
            unsafe { SetCapture(hwnd) };
            with_state(|s| match hit {
                Some(Element::Slider) => {
                    s.dragging_slider = true;
                    let v = layout.slider_value(x);
                    s.settings.intensity = v;
                    let _ = s.sender.send(UiCommand::Intensity(v));
                }
                Some(Element::Mode(m)) => {
                    s.settings.mode = m;
                    let _ = s.sender.send(UiCommand::Mode(m));
                }
                Some(Element::Fps30) => {
                    s.settings.fps = 30;
                    let _ = s.sender.send(UiCommand::Fps(30));
                }
                Some(Element::Fps60) => {
                    s.settings.fps = 60;
                    let _ = s.sender.send(UiCommand::Fps(60));
                }
                Some(Element::TogglePause) => {
                    s.settings.paused = !s.settings.paused;
                    let _ = s.sender.send(UiCommand::TogglePause);
                }
                Some(Element::ToggleAutostart) => {
                    s.settings.autostart = !s.settings.autostart;
                    let _ = s.sender.send(UiCommand::ToggleAutostart);
                }
                Some(Element::ToggleFullscreen) => {
                    s.settings.pause_on_fullscreen = !s.settings.pause_on_fullscreen;
                    let _ = s.sender.send(UiCommand::ToggleFullscreen);
                }
                Some(Element::ToggleBattery) => {
                    s.settings.pause_on_battery = !s.settings.pause_on_battery;
                    let _ = s.sender.send(UiCommand::ToggleBattery);
                }
                Some(Element::Repo) => {
                    let _ = s.sender.send(UiCommand::OpenRepo);
                }
                Some(Element::Close) | Some(Element::Done) => {
                    unsafe { ShowWindow(hwnd, SW_HIDE) };
                }
                None => {}
            });
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_LBUTTONUP => {
            with_state(|s| s.dragging_slider = false);
            unsafe { ReleaseCapture() };
            0
        }
        WM_CAPTURECHANGED => {
            with_state(|s| s.dragging_slider = false);
            0
        }
        WM_SETCURSOR => {
            let hover = with_state(|s| s.hover).unwrap_or(None);
            let hit_test = (lparam as u32) & 0xFFFF;
            if hit_test == HTCLIENT && hover.is_some() {
                unsafe { SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND)) };
                return 1;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as usize {
                unsafe { ShowWindow(hwnd, SW_HIDE) };
            }
            0
        }
        WM_DPICHANGED => {
            let dpi = (wparam & 0xFFFF) as u32;
            with_window(|w| {
                let scale = dpi as f32 / 96.0;
                w.fonts = Fonts::new(scale);
            });
            // lParam points at the suggested rectangle for the new DPI.
            let suggested = &*(lparam as *const RECT);
            unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_CLOSE => {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn centered_origin(w: i32, h: i32) -> (i32, i32) {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    let mut work = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut info) != 0 {
            work = info.rcWork;
        }
    }
    (
        work.left + (work.right - work.left - w) / 2,
        work.top + (work.bottom - work.top - h) / 2,
    )
}

/// A fresh command channel between the window and the app.
pub fn channel() -> (Sender<UiCommand>, Receiver<UiCommand>) {
    std::sync::mpsc::channel()
}

/// Called by the app on shutdown so the window (and its GDI objects) is
/// destroyed through RAII instead of being reclaimed by the OS.
pub fn destroy() {
    UI_WINDOW.with(|cell| {
        cell.borrow_mut().take();
    });
}
