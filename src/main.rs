//! Snowfall - entry point.
//!
//! A tray-only Windows app: creates the hidden message window and the
//! per-monitor overlays, then runs the frame loop until "Quit".

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod overlay;
mod platform;
mod ui;

use std::ptr;

use snowfall::logging::{self, log};
use snowfall::sim::WeatherMode;

use app::AppOptions;
use platform::wide;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS,
};
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let options = match parse_args(&args) {
        ParsedArgs::Run(o) => o,
        ParsedArgs::Exit => return,
    };

    logging::init();
    install_panic_hook();

    if !single_instance() {
        log("INFO", "another instance is already running; exiting");
        return;
    }

    unsafe {
        // Per-Monitor DPI Awareness V2 before any window exists.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }

    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    if !overlay::register_class(hinstance) {
        log("ERROR", &platform::last_error("RegisterClassExW(overlay)"));
        return;
    }
    let msg_hwnd = app::create_message_window(hinstance);
    if msg_hwnd.is_null() {
        log("ERROR", &platform::last_error("CreateWindowExW(message)"));
        return;
    }

    let Some(mut application) = app::App::new(hinstance, msg_hwnd, options) else {
        log("ERROR", "could not initialise the application");
        return;
    };
    let code = application.run();
    // Drop overlays, tray and handles before exiting so RAII cleanup runs.
    drop(application);
    std::process::exit(code);
}

enum ParsedArgs {
    Run(AppOptions),
    Exit,
}

const USAGE: &str = "\
Snowfall - seasonal weather overlay for Windows

Usage: snowfall [options]

Options:
  --mode <snow|rain|leaves|sakura|fireworks>  Weather mode for this run
  --intensity <0.1-2.0>                       Particle amount
  --paused                                   Start paused
  --no-pause                                 Ignore fullscreen/battery pause (testing)
  --open-settings                            Open the settings window at startup
  --smoke <seconds>                          Run for N seconds then exit (testing)
  --help                                     Show this help
";

fn parse_args(args: &[String]) -> ParsedArgs {
    let mut options = AppOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                show_usage();
                return ParsedArgs::Exit;
            }
            "--mode" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    return bad_arg("--mode needs a value");
                };
                match WeatherMode::from_slug(v) {
                    Some(m) => options.mode = Some(m),
                    None => return bad_arg(&format!("unknown mode '{v}'")),
                }
            }
            "--intensity" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    return bad_arg("--intensity needs a value");
                };
                match v.parse::<f32>() {
                    Ok(f) => options.intensity = Some(f),
                    Err(_) => return bad_arg("--intensity must be a number"),
                }
            }
            "--paused" => options.paused = true,
            "--no-pause" => options.no_pause = true,
            "--open-settings" => options.open_settings = true,
            "--smoke" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    return bad_arg("--smoke needs a number of seconds");
                };
                match v.parse::<f32>() {
                    Ok(f) if f > 0.0 => options.smoke_seconds = Some(f),
                    _ => return bad_arg("--smoke must be a positive number"),
                }
            }
            other => return bad_arg(&format!("unknown option '{other}'")),
        }
        i += 1;
    }
    ParsedArgs::Run(options)
}

fn bad_arg(message: &str) -> ParsedArgs {
    log_startup(&format!("error: {message}\n\n{USAGE}"));
    ParsedArgs::Exit
}

fn show_usage() {
    log_startup(USAGE);
}

fn log_startup(text: &str) {
    #[cfg(debug_assertions)]
    println!("{text}");
    #[cfg(not(debug_assertions))]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
        let body = wide(text);
        let caption = wide("Snowfall");
        MessageBoxW(
            ptr::null_mut(),
            body.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn single_instance() -> bool {
    unsafe {
        let name = wide("Local\\SnowfallOverlayInstance");
        let mutex = CreateMutexW(ptr::null(), 1, name.as_ptr());
        if mutex.is_null() {
            return true; // can't tell; let it run
        }
        // The handle is intentionally kept for the life of the process.
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log("ERROR", &format!("panic: {info}"));
        previous(info);
    }));
}
