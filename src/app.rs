//! Application shell: message loop, tray commands, timers and power policy.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use crate::overlay::{OverlayManager, REBUILD_REQUESTED};
use crate::platform::monitors::{self, Monitor};
use crate::platform::tray::{self, TrayCommand, TrayIcon};
use crate::platform::{autostart, cursor_pos, power, wide, windows};
use crate::ui::{self, UiCommand};
use snowfall::logging::log;
use snowfall::render::sprites::Sprites;
use snowfall::settings::{self, Settings};
use snowfall::sim::{Pointer, Rect, TrackedWindow, WeatherMode, World};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
    POWERBROADCAST_SETTING,
};
use windows_sys::Win32::System::Threading::{
    CreateWaitableTimerExW, CreateWaitableTimerW, SetWaitableTimer,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, TranslateMessage, MSG, PM_REMOVE,
    QS_ALLINPUT, SW_SHOWNORMAL, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP,
    WM_POWERBROADCAST, WM_QUIT, WM_RBUTTONUP, WNDCLASSEXW, WS_POPUP,
};

const MESSAGE_CLASS: &str = "SnowfallMessage";
const HOTKEY_PAUSE_ID: i32 = 1;
const HOTKEY_QUIT_ID: i32 = 2;
const HOTKEY_ENABLE_ID: i32 = 3;
const HOTKEY_MODS: u32 = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
const HOTKEY_ENABLE_MODS: u32 = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
const HOTKEY_PAUSE_VK: u32 = b'S' as u32;
const HOTKEY_QUIT_VK: u32 = b'D' as u32;
const HOTKEY_ENABLE_VK: u32 = b'G' as u32;
const PBT_APMSUSPEND: u32 = 0x0004;
const PBT_APMRESUMESUSPEND: u32 = 0x0007;
const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;
const PBT_POWERSETTINGCHANGE: u32 = 0x801B;
const DEVICE_NOTIFY_WINDOW_HANDLE: u32 = 0;

/// {6FE69556-704A-47A0-8F24-C28D936FDA47} - console display state (on/off/dim).
const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID {
    data1: 0x6FE6_9556,
    data2: 0x704A,
    data3: 0x47A0,
    data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
};

static TRAY_EVENT: AtomicU32 = AtomicU32::new(0);
static TRAY_RECREATE: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static HOTKEY_PRESSED: AtomicBool = AtomicBool::new(false);
static QUIT_HOTKEY_PRESSED: AtomicBool = AtomicBool::new(false);
static ENABLE_HOTKEY_PRESSED: AtomicBool = AtomicBool::new(false);
static SUSPENDED: AtomicBool = AtomicBool::new(false);
static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);

/// Options parsed from the command line.
#[derive(Default, Clone)]
pub struct AppOptions {
    pub smoke_seconds: Option<f32>,
    pub mode: Option<WeatherMode>,
    pub intensity: Option<f32>,
    pub paused: bool,
    /// Ignore fullscreen / battery pause (used by smoke tests).
    pub no_pause: bool,
    /// Open the settings window at startup.
    pub open_settings: bool,
}

pub fn create_message_window(hinstance: HINSTANCE) -> HWND {
    unsafe {
        let class_name = wide(MESSAGE_CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(message_proc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class_name.as_ptr();
        RegisterClassExW(&wc);
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            ptr::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    }
}

unsafe extern "system" fn message_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_created != 0 && msg == taskbar_created {
        TRAY_RECREATE.store(true, Ordering::Relaxed);
        return 0;
    }
    match msg {
        tray::TRAY_CALLBACK => {
            // lParam is the raw mouse message (icon version 0). Forward it so the
            // main loop can ignore hover and only react to real clicks.
            TRAY_EVENT.store(lparam as u32, Ordering::Relaxed);
            0
        }
        WM_HOTKEY => {
            match wparam as i32 {
                HOTKEY_PAUSE_ID => HOTKEY_PRESSED.store(true, Ordering::Relaxed),
                HOTKEY_QUIT_ID => QUIT_HOTKEY_PRESSED.store(true, Ordering::Relaxed),
                HOTKEY_ENABLE_ID => ENABLE_HOTKEY_PRESSED.store(true, Ordering::Relaxed),
                _ => {}
            }
            0
        }
        WM_POWERBROADCAST => {
            match wparam as u32 {
                PBT_APMSUSPEND => SUSPENDED.store(true, Ordering::Relaxed),
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                    SUSPENDED.store(false, Ordering::Relaxed)
                }
                PBT_POWERSETTINGCHANGE => {
                    // POWERBROADCAST_SETTING is followed by the variable-length data.
                    let ps = &*(lparam as *const POWERBROADCAST_SETTING);
                    if guid_eq(&ps.PowerSetting, &GUID_CONSOLE_DISPLAY_STATE) && ps.DataLength >= 4
                    {
                        let state = std::ptr::read_unaligned(ps.Data.as_ptr() as *const u32);
                        DISPLAY_OFF.store(state == 0, Ordering::Relaxed);
                    }
                }
                _ => {}
            }
            1 // TRUE: handled
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

pub struct App {
    hinstance: HINSTANCE,
    msg_hwnd: HWND,
    timer: HANDLE,
    qpc_freq: i64,
    last_qpc: i64,

    settings: Settings,
    world: World,
    overlays: OverlayManager,
    sprites: Sprites,
    tray: Option<TrayIcon>,
    power_notify: HPOWERNOTIFY,
    ui_tx: Sender<UiCommand>,
    ui_rx: Receiver<UiCommand>,

    monitors: Vec<Monitor>,
    tracked: Vec<TrackedWindow>,
    taskbars: Vec<Rect>,
    last_pointer: (f32, f32),

    surface_acc: f32,
    power_acc: f32,
    monitor_acc: f32,
    stat_acc: f32,
    paused_by_power: bool,
    /// Set by Ctrl+Alt+G: suppresses automatic pause for the rest of the run.
    power_override: bool,
    no_pause: bool,
    frames: u64,
    // Frame-cost accumulators (seconds) for the health log.
    sim_seconds: f64,
    started: Instant,
    smoke_seconds: Option<f32>,
    quit: bool,
}

impl App {
    pub fn new(hinstance: HINSTANCE, msg_hwnd: HWND, options: AppOptions) -> Option<Self> {
        let monitors = monitors::enumerate();
        let bounds = monitors::virtual_bounds(&monitors);
        let monitor_rects: Vec<Rect> = monitors.iter().map(|m| m.rect).collect();

        let mut settings = settings::load();
        settings.autostart = autostart::is_enabled();
        if let Some(m) = options.mode {
            settings.mode = m;
        }
        if let Some(i) = options.intensity {
            settings.intensity = i;
        }
        settings.sanitize();
        if options.paused {
            settings.paused = true;
        }

        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5EED);
        let mut world = World::new(bounds, monitor_rects, seed);
        world.set_intensity(settings.intensity);
        world.wind = settings.wind;
        world.set_mode_immediate(settings.mode);

        let sprites = Sprites::new();
        let overlays = OverlayManager::new(hinstance, &monitors);
        let tray = TrayIcon::new(msg_hwnd, settings.mode, &sprites);

        let timer = create_timer(settings.fps)?;

        let mut qpc_freq = 0i64;
        let mut now = 0i64;
        unsafe {
            QueryPerformanceFrequency(&mut qpc_freq);
            QueryPerformanceCounter(&mut now);
        }
        if qpc_freq == 0 {
            qpc_freq = 1;
        }
        let first_pointer = cursor_pos().unwrap_or((0.0, 0.0));

        // Re-add the tray icon when Explorer restarts, and listen for
        // display on/off so we never render to a sleeping screen.
        let taskbar_msg = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        TASKBAR_CREATED.store(taskbar_msg, Ordering::Relaxed);
        let power_notify = unsafe {
            RegisterPowerSettingNotification(
                msg_hwnd,
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        };
        let (ui_tx, ui_rx) = ui::channel();

        let mut app = Self {
            hinstance,
            msg_hwnd,
            timer,
            qpc_freq,
            last_qpc: now,
            settings,
            world,
            overlays,
            sprites,
            tray,
            power_notify,
            ui_tx,
            ui_rx,
            monitors,
            tracked: Vec::new(),
            taskbars: Vec::new(),
            last_pointer: first_pointer,
            surface_acc: 0.0,
            power_acc: 1.0, // check immediately
            monitor_acc: 2.0,
            stat_acc: 0.0,
            paused_by_power: false,
            power_override: false,
            no_pause: options.no_pause,
            frames: 0,
            sim_seconds: 0.0,
            started: Instant::now(),
            smoke_seconds: options.smoke_seconds,
            quit: false,
        };
        app.tracked = Vec::new();
        windows::tracked_windows(&mut app.tracked);
        windows::taskbars(&mut app.taskbars);
        if options.open_settings {
            app.open_settings();
        }

        // Global hotkeys: Ctrl+Alt+S toggles pause, Ctrl+Alt+G enables,
        // Ctrl+Alt+D quits.
        let pause_ok =
            unsafe { RegisterHotKey(msg_hwnd, HOTKEY_PAUSE_ID, HOTKEY_MODS as _, HOTKEY_PAUSE_VK) }
                != 0;
        if !pause_ok {
            log("WARN", "could not register Ctrl+Alt+S hotkey");
        }
        let quit_ok =
            unsafe { RegisterHotKey(msg_hwnd, HOTKEY_QUIT_ID, HOTKEY_MODS as _, HOTKEY_QUIT_VK) }
                != 0;
        if !quit_ok {
            log("WARN", "could not register Ctrl+Alt+D hotkey");
        }
        let enable_ok = unsafe {
            RegisterHotKey(
                msg_hwnd,
                HOTKEY_ENABLE_ID,
                HOTKEY_ENABLE_MODS as _,
                HOTKEY_ENABLE_VK,
            )
        } != 0;
        if !enable_ok {
            log("WARN", "could not register Ctrl+Alt+G hotkey");
        }

        log(
            "INFO",
            &format!(
                "monitors={} bounds={:?} mode={} intensity={:.2}",
                app.monitors.len(),
                app.world.bounds,
                app.settings.mode.slug(),
                app.settings.intensity
            ),
        );
        Some(app)
    }

    pub fn run(&mut self) -> i32 {
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while !self.quit {
            let wait =
                unsafe { MsgWaitForMultipleObjectsEx(1, &self.timer, INFINITE, QS_ALLINPUT, 0) };

            loop {
                let got = unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) };
                if got == 0 {
                    break;
                }
                if msg.message == WM_QUIT {
                    self.quit = true;
                    break;
                }
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            if wait == WAIT_OBJECT_0 {
                let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.on_timer()));
                if ok.is_err() {
                    log("ERROR", "panic in frame loop; shutting down");
                    self.quit = true;
                }
            } else if wait == u32::MAX {
                // WAIT_FAILED: never busy-spin on a broken wait handle.
                log("ERROR", "MsgWaitForMultipleObjectsEx failed; shutting down");
                self.quit = true;
            }

            let event = TRAY_EVENT.swap(0, Ordering::Relaxed);
            if event != 0 {
                match event {
                    WM_RBUTTONUP | WM_CONTEXTMENU => self.on_tray(),
                    WM_LBUTTONUP => self.toggle_pause(),
                    _ => {}
                }
            }
            if TRAY_RECREATE.swap(false, Ordering::Relaxed) {
                if let Some(tray) = self.tray.as_mut() {
                    tray.readd();
                }
            }
            if HOTKEY_PRESSED.swap(false, Ordering::Relaxed) {
                self.toggle_pause();
            }
            if ENABLE_HOTKEY_PRESSED.swap(false, Ordering::Relaxed) {
                self.enable_weather();
            }
            if QUIT_HOTKEY_PRESSED.swap(false, Ordering::Relaxed) {
                log("INFO", "quit hotkey pressed");
                self.quit = true;
            }
            if REBUILD_REQUESTED.swap(false, Ordering::Relaxed) {
                self.refresh_monitors();
            }
            while let Ok(cmd) = self.ui_rx.try_recv() {
                self.apply_ui_command(cmd);
            }
        }
        self.shutdown();
        0
    }

    fn on_timer(&mut self) {
        let mut now = 0i64;
        unsafe { QueryPerformanceCounter(&mut now) };
        let dt = ((now - self.last_qpc) as f32 / self.qpc_freq as f32).clamp(0.0, 1.0 / 30.0);
        self.last_qpc = now;
        if dt <= 0.0 {
            return;
        }
        self.frames += 1;

        // Cursor position + velocity (used for leaf scattering).
        if let Some((x, y)) = cursor_pos() {
            let (px, py) = self.last_pointer;
            let vx = ((x - px) / dt).clamp(-4000.0, 4000.0);
            let vy = ((y - py) / dt).clamp(-4000.0, 4000.0);
            self.world.pointer = Pointer { x, y, vx, vy };
            self.last_pointer = (x, y);
        }

        // Power / fullscreen / lock / display / suspend checks once a second.
        self.power_acc += dt;
        if self.power_acc >= 1.0 {
            self.power_acc = 0.0;
            let (mut pause, mut reason) = if self.no_pause {
                (false, "")
            } else {
                power::should_pause(
                    self.settings.pause_on_fullscreen,
                    self.settings.pause_on_battery,
                )
            };
            if !self.no_pause && !pause {
                if SUSPENDED.load(Ordering::Relaxed) {
                    pause = true;
                    reason = "system suspended";
                } else if DISPLAY_OFF.load(Ordering::Relaxed) {
                    pause = true;
                    reason = "display off";
                }
            }
            if self.power_override {
                pause = false;
            }
            if pause != self.paused_by_power {
                if pause {
                    log("INFO", &format!("pausing ({reason})"));
                    // Get out of the way entirely: no frozen flakes on top of a
                    // game or a lock screen.
                    self.overlays.set_visible(false);
                } else {
                    log("INFO", "resuming");
                    self.overlays.set_visible(true);
                }
            }
            self.paused_by_power = pause;
        }

        // Monitor hot-plug + topmost re-assertion every two seconds.
        self.monitor_acc += dt;
        if self.monitor_acc >= 2.0 {
            self.monitor_acc = 0.0;
            self.refresh_monitors();
            self.overlays.reassert_topmost();
        }

        let running = !(self.settings.paused || self.paused_by_power);
        if running {
            // Window rectangles are polled at 30 Hz; particle physics runs at
            // the full frame rate.
            self.surface_acc += dt;
            if self.surface_acc >= 1.0 / 30.0 {
                self.surface_acc = 0.0;
                windows::tracked_windows(&mut self.tracked);
                windows::taskbars(&mut self.taskbars);
            }

            let t0 = Instant::now();
            self.world.update(dt, &self.tracked, &self.taskbars);
            let t1 = Instant::now();
            self.overlays.present(&self.world, &self.sprites);
            self.sim_seconds += (t1 - t0).as_secs_f64();
        }

        // Periodic health line for the log.
        self.stat_acc += dt;
        if self.stat_acc >= 10.0 {
            self.stat_acc = 0.0;
            let elapsed = self.started.elapsed().as_secs_f32();
            log(
                "INFO",
                &format!(
                    "fps~{:.1} particles={} ledges={} paused={}",
                    self.frames as f32 / elapsed.max(0.001),
                    self.world.live_particles(),
                    self.world.surfaces.surfaces.len(),
                    self.settings.paused || self.paused_by_power
                ),
            );
        }

        if let Some(limit) = self.smoke_seconds {
            if self.started.elapsed().as_secs_f32() >= limit {
                log(
                    "INFO",
                    &format!(
                        "smoke test finished: {} frames in {:.1}s, particles={}",
                        self.frames,
                        self.started.elapsed().as_secs_f32(),
                        self.world.live_particles()
                    ),
                );
                self.quit = true;
            }
        }
    }

    fn on_tray(&mut self) {
        let snapshot = self.settings.clone();
        let cmd = match self.tray.as_mut() {
            Some(tray) => tray.show_menu(&snapshot),
            None => None,
        };
        let Some(cmd) = cmd else { return };
        match cmd {
            TrayCommand::Mode(m) => self.set_mode(m),
            TrayCommand::Intensity(v) => self.set_intensity(v),
            TrayCommand::TogglePause => self.toggle_pause(),
            TrayCommand::ToggleAutostart => self.set_autostart(!self.settings.autostart),
            TrayCommand::OpenSettings => self.open_settings(),
            TrayCommand::Quit => self.quit = true,
        }
    }

    fn set_mode(&mut self, m: WeatherMode) {
        self.settings.mode = m;
        self.world.set_mode(m);
        if let Some(tray) = self.tray.as_mut() {
            tray.set_mode(m, &self.sprites);
        }
        log("INFO", &format!("mode -> {}", m.slug()));
        self.save_settings();
        self.sync_ui();
    }

    fn set_intensity(&mut self, v: f32) {
        self.settings.intensity = v;
        self.world.set_intensity(v);
        log("INFO", &format!("intensity -> {v:.2}"));
        self.save_settings();
        self.sync_ui();
    }

    fn set_autostart(&mut self, on: bool) {
        if autostart::set_enabled(on) {
            self.settings.autostart = on;
            log("INFO", &format!("autostart -> {on}"));
            self.save_settings();
        } else {
            log("WARN", "could not update the Run registry key");
        }
        self.sync_ui();
    }

    fn set_fps(&mut self, fps: u32) {
        if fps != 30 && fps != 60 {
            return;
        }
        self.settings.fps = fps;
        self.rearm_timer();
        log("INFO", &format!("fps -> {fps}"));
        self.save_settings();
        self.sync_ui();
    }

    fn rearm_timer(&self) {
        let period = (1000 / self.settings.fps.max(1)) as i32;
        let due: i64 = -10_000;
        unsafe { SetWaitableTimer(self.timer, &due, period, None, ptr::null(), 0) };
    }

    fn open_settings(&mut self) {
        if ui::create(self.hinstance, self.ui_tx.clone(), &self.settings).is_some() {
            ui::show(&self.settings);
        }
    }

    /// Push the real settings into the window (if it exists) and repaint it.
    fn sync_ui(&self) {
        ui::sync_settings(&self.settings);
        if let Some(hwnd) = ui::hwnd() {
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }

    fn apply_ui_command(&mut self, cmd: UiCommand) {
        log("INFO", &format!("ui command: {cmd:?}"));
        match cmd {
            UiCommand::Mode(m) => self.set_mode(m),
            UiCommand::Intensity(v) => self.set_intensity(v),
            UiCommand::TogglePause => self.toggle_pause(),
            UiCommand::ToggleAutostart => self.set_autostart(!self.settings.autostart),
            UiCommand::ToggleFullscreen => {
                self.settings.pause_on_fullscreen = !self.settings.pause_on_fullscreen;
                self.save_settings();
                self.sync_ui();
            }
            UiCommand::ToggleBattery => {
                self.settings.pause_on_battery = !self.settings.pause_on_battery;
                self.save_settings();
                self.sync_ui();
            }
            UiCommand::Fps(v) => self.set_fps(v),
            UiCommand::OpenRepo => open_repo(),
        }
    }

    fn toggle_pause(&mut self) {
        self.settings.paused = !self.settings.paused;
        log("INFO", &format!("paused -> {}", self.settings.paused));
        self.save_settings();
        self.sync_ui();
    }

    /// Ctrl+Alt+G: toggle the weather. It used to only resume, which made the
    /// key feel dead whenever the weather was already running. Toggling always
    /// gives feedback, and resuming also overrides the automatic power pause.
    fn enable_weather(&mut self) {
        let paused = self.settings.paused || self.paused_by_power;
        if !paused {
            self.toggle_pause();
            return;
        }
        self.settings.paused = false;
        if self.paused_by_power {
            self.power_override = true;
            self.paused_by_power = false;
            self.overlays.set_visible(true);
        }
        log("INFO", "enabled via hotkey");
        self.save_settings();
        self.sync_ui();
    }

    fn save_settings(&self) {
        if let Err(e) = settings::save(&self.settings) {
            log("WARN", &format!("could not save settings: {e}"));
        }
    }

    fn refresh_monitors(&mut self) {
        let current = monitors::enumerate();
        let same = current.len() == self.monitors.len()
            && current
                .iter()
                .zip(&self.monitors)
                .all(|(a, b)| a.rect == b.rect);
        if same {
            return;
        }
        self.monitors = current;
        let bounds = monitors::virtual_bounds(&self.monitors);
        let rects: Vec<Rect> = self.monitors.iter().map(|m| m.rect).collect();
        self.world.set_monitors(bounds, rects);
        self.overlays.rebuild(self.hinstance, &self.monitors);
        log(
            "INFO",
            &format!(
                "display configuration changed ({} monitors)",
                self.monitors.len()
            ),
        );
    }

    fn shutdown(&mut self) {
        let elapsed = self.started.elapsed().as_secs_f32().max(0.001);
        let frames = self.frames.max(1) as f64;
        log(
            "INFO",
            &format!(
                "shutting down: {:.1} fps average over {:.1}s, {} frames, sim {:.2} ms/frame, raster {:.2} ms/frame, push {:.2} ms/frame",
                self.frames as f32 / elapsed,
                elapsed,
                self.frames,
                self.sim_seconds * 1000.0 / frames,
                self.overlays.render_seconds * 1000.0 / frames,
                self.overlays.push_seconds * 1000.0 / frames
            ),
        );
        self.save_settings();
        self.tray = None;
        ui::destroy();
        unsafe {
            UnregisterHotKey(self.msg_hwnd, HOTKEY_PAUSE_ID);
            UnregisterHotKey(self.msg_hwnd, HOTKEY_QUIT_ID);
            UnregisterHotKey(self.msg_hwnd, HOTKEY_ENABLE_ID);
            if self.power_notify != 0 {
                UnregisterPowerSettingNotification(self.power_notify);
            }
            windows_sys::Win32::Foundation::CloseHandle(self.timer);
        }
    }
}

fn open_repo() {
    const REPO_URL: &str = "https://github.com/DhruvProgrammer/snowfall";
    unsafe {
        let op = wide("open");
        let url = wide(REPO_URL);
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn create_timer(fps: u32) -> Option<HANDLE> {
    let period = (1000 / fps.max(1)).max(1) as i32;
    let due: i64 = -10_000; // 1 ms
    unsafe {
        let mut timer = CreateWaitableTimerExW(
            ptr::null(),
            ptr::null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        );
        if timer.is_null() {
            timer = CreateWaitableTimerW(ptr::null(), 0, ptr::null());
        }
        if timer.is_null() {
            return None;
        }
        if SetWaitableTimer(timer, &due, period, None, ptr::null(), 0) == 0 {
            windows_sys::Win32::Foundation::CloseHandle(timer);
            return None;
        }
        Some(timer)
    }
}

// Keep the c_void import used on all windows-sys versions.
#[allow(dead_code)]
fn _assert_handle(_h: *mut c_void) {}
