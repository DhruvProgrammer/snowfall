<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Snowfall logo - snow crystal on a navy rounded square">
</p>

<h1 align="center">Snowfall</h1>

<p align="center">
  <strong>Animated seasonal weather for your Windows desktop</strong><br>
  Snow, rain, autumn leaves, sakura petals and fireworks that pile up on your real windows - without ever getting in your way.
</p>

<p align="center">
  <a href="https://github.com/DhruvProgrammer/snowfall/releases"><img alt="Release" src="https://img.shields.io/github/v/release/DhruvProgrammer/snowfall?color=0B1A55"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-BFE3FF"></a>
  <img alt="Platform: Windows 10 | 11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6">
  <img alt="Made with Rust" src="https://img.shields.io/badge/made%20with-Rust-E2762D">
  <img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-2ea44f">
</p>

---

Snowfall is a free, open-source Windows tray app that draws animated weather **on top of your desktop and every window**: falling snow that accumulates on title bars, rain that splashes where it lands, autumn leaves you can sweep with the mouse, soft sakura petals, and occasional fireworks. It is a native Rust app - no Electron, no browser engine, no installer bloat - and the overlay is fully **click-through**, so you keep working as if it weren't there.

## Highlights

- **Five seasonal effects** - Snow, Rain, Leaves, Sakura and Fireworks, switchable instantly from the tray menu.
- **Settings window** - a small, calm UI for effect, amount, frame rate, pause and autostart rules, drawn in the app's own seasonal palette.
- **Weather that reacts to your real windows** - flakes, leaves and petals land on the top edge of every visible window and the taskbar; piles slide off when a window is dragged, resized, minimised or closed.
- **Occlusion-aware** - snow only rests on window edges that are actually visible, not on parts hidden behind other windows.
- **Click-through by design** - `WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE`: clicks, drags and typing always reach the app underneath.
- **Mouse interaction** - moving the pointer through a leaf pile scatters it.
- **Light on resources** - a ~760 KB native binary, one layered window per monitor, and automatic pause when a fullscreen app, the lock screen or battery power is detected.
- **Private by construction** - no screen capture, no telemetry, no network access. Snowfall only ever reads window rectangles and the cursor position.
- **Original art** - every flake, leaf, petal and burst is drawn procedurally; nothing is copied from another product.
- **Multi-monitor and DPI aware** - Per-Monitor DPI Awareness V2, one overlay per display, hot-plug recovery.

## Supported effects

| Effect | Season | What it does on screen |
|---|---|---|
| ❄ **Snow** | Winter | Soft flakes fall in three parallax layers with sway and pile up on window tops and the taskbar. Dragging a window makes its pile slide off. |
| 🌧 **Rain** | Any | Fast streaks fall with wind, splash into droplets and rings on window tops, and lightning occasionally flashes the screen. |
| 🍂 **Leaves** | Autumn | Warm leaves tumble and rotate, settle on ledges, and scatter away when the mouse sweeps through them. |
| 🌸 **Sakura** | Spring | Pink petals drift slowly, rest on window edges for a long while, then gently fade. |
| 🎆 **Fireworks** | Celebrations | Shells rise from the bottom of the screen and burst into sphere, ring or willow patterns with gravity and fading embers. |

## Settings window

Right-click the tray icon and choose **Settings...** (or launch with `--open-settings`) to get a proper little control panel instead of hunting through menus:

![Snowfall settings window](docs/media/settings-window.png)

It controls the effect, the amount slider, the frame rate (30/60 fps) and the behavior toggles (paused, start with Windows, pause on fullscreen apps, pause on battery). Changes apply live to the running overlay and persist to `%APPDATA%\Snowfall\settings.json`. The window is a normal window - never topmost over your apps - and closes back to the tray.

## Install

### Option 1 - Download the release (recommended)

1. Open the [Releases page](https://github.com/DhruvProgrammer/snowfall/releases).
2. Download `snowfall.exe` from the latest release.
3. Run it. Snowfall lives in the **system tray** - there is no installer and no wizard.
4. Right-click the tray icon to choose an effect, change the amount, pause, or quit.

> **Windows SmartScreen:** the release build is not code-signed yet, so Windows may show *"Windows protected your PC"*. Choose **More info → Run anyway**. Code signing is on the roadmap.

**Requirements:** Windows 10 or Windows 11, 64-bit. That's it.

### Option 2 - Build from source

You need [Rust](https://rustup.rs/) (stable, 1.74+). On Windows the GNU or MSVC toolchain both work.

```powershell
git clone https://github.com/DhruvProgrammer/snowfall.git
cd snowfall
cargo build --release
```

The executable is written to `target\release\snowfall.exe`. Run it:

```powershell
.\target\release\snowfall.exe
```

For a development build with a console attached:

```powershell
cargo run
```

## Usage

1. Launch `snowfall.exe`. A tray icon appears near the clock.
2. **Right-click the tray icon** for the menu:
   - pick **Snow / Rain / Leaves / Sakura / Fireworks**
   - **Amount** - 25% to 200% particle intensity
   - **Paused**
   - **Settings...** - the full control panel (effect, amount, fps, behavior)
   - **Start with Windows** (per-user autostart, no admin needed)
   - **Quit**
3. Press **Ctrl+Alt+S** anywhere to pause or resume instantly, **Ctrl+Shift+F** to force the weather back on, or **Ctrl+Alt+D** to quit Snowfall.
4. Keep working - the overlay never takes focus and never blocks input.
5. Drag a window and watch its snow pile slide off.

Settings persist in `%APPDATA%\Snowfall\settings.json`; logs live in `%LOCALAPPDATA%\Snowfall\logs\`. To remove Snowfall completely: quit it, disable *Start with Windows*, and delete the exe plus those two folders.

### Command line

Handy for scripting and for testing:

```text
snowfall.exe [--mode snow|rain|leaves|sakura|fireworks]
             [--intensity 0.1..2.0] [--paused] [--no-pause]
             [--open-settings] [--smoke <seconds>] [--help]
```

`--open-settings` shows the settings window on launch. `--smoke` runs for N seconds and exits - useful to check the app starts on your machine. `--no-pause` ignores the fullscreen/battery pause for testing.

## Performance and politeness

Snowfall is built to run all day unnoticed:

| Metric | Value |
|---|---|
| Executable size | ~820 KB (single native exe, no runtime) |
| Frame loop | 60 fps (30 fps configurable in `settings.json`) |
| Simulation cost | ~0.07 ms per frame |
| Typical CPU | ≈ 0.3 of one core at 1080p with default snow on a 4-core VM (≈ 7% in Task Manager); far lower as a share of total CPU on modern many-core laptops |
| Paused CPU | ~0% - the message loop sleeps, nothing is drawn |
| GPU | No GPU context is created; the overlay is composited by DWM from a software-rendered layered window |

Politeness rules built in:

- Pauses automatically when a **fullscreen app or game** is in the foreground, the session is **locked**, or (optionally) when running on **battery**.
- Idles without redrawing when there is nothing on screen.
- Runs at **below-normal priority**.
- Never captures the screen, never injects into other processes, and reads only window rectangles and the cursor position.
- Recovers from monitor unplug/replug, DPI changes and resolution changes.

> Numbers measured on a 1920×1080 virtual machine with 4 logical cores, Windows 11, Snowfall 0.1.0. Your mileage will vary with display count and intensity.

## Privacy and security

- **No screen capture** - the overlay draws pixels; it never reads what is on your screen.
- **No telemetry, analytics or crash reporting.**
- **No network access** - Snowfall makes no HTTP requests and has no updater.
- **No hooks or injection** - no global mouse/keyboard hooks, no DLL injection, no drivers, no services.
- **Minimal persistence** - one JSON settings file and an optional `HKCU\...\Run` value for autostart, both removable.
- The source is small and MIT-licensed - you can audit or rebuild it yourself.

## How it works (short version)

```
Win32 overlay windows (one per monitor, click-through)
        │  UpdateLayeredWindow (premultiplied BGRA)
        ▼
Software canvas ── procedural sprites ── pile heightmaps
        ▲
Simulation core (pure Rust, no Win32): particles, ledges, effects
        ▲
Window tracker (DWM extended frame bounds, Z-order, occlusion)
```

- The overlay is a borderless `WS_POPUP` window with `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, one per monitor.
- Every frame the tracker rebuilds window ledges from `EnumWindows` + `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`, filtering minimised, cloaked, tool and shell windows. Hidden segments are removed by 1D interval subtraction over Z-order.
- Each ledge keeps a per-column heightmap (4 px columns, capped at 18 px) that particles add to when they land; moving a window releases its pile as falling clumps.
- The simulation is a fixed-timestep, allocation-free particle pool - and it has no Win32 calls at all, which is why it's covered by 40+ headless tests.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full design.

## FAQ

### Is Snowfall really free?
Yes - MIT licensed, no paid tier, no subscription, no ads.

### Does it work on Windows 10 and 11?
Yes, on 64-bit Windows 10 and 11. It is a plain desktop app; no admin rights are required.

### Can I keep working while it snows?
Yes. The overlay is click-through and non-activating: clicks, drags, typing and Alt-Tab all behave normally.

### Does Snowfall record my screen or send data anywhere?
No. It does not capture the screen, has no telemetry and makes no network calls. Its only persistence is your local settings file and an optional autostart registry value.

### Does the snow really pile up on windows?
Yes - on the top edge of every visible window and the taskbar. The pile follows the window's real DWM bounds (not the invisible resize border), ignores hidden parts, and falls off when the window moves or closes.

### How do I pause or quit it?
`Ctrl+Alt+S` toggles pause, `Ctrl+Shift+F` forces the weather back on (it also overrides the automatic fullscreen/battery pause for the rest of the run) and `Ctrl+Alt+D` quits. The tray menu has Pause and Quit too; quitting removes the tray icon and exits cleanly.

### Why is CPU higher than the README says on my machine?
Cost scales with resolution, monitor count and the Amount setting. Try lowering Amount in the tray menu, or pause when you don't need it. Fullscreen apps are detected and paused automatically.

### Will it affect games?
Exclusive-fullscreen games are detected and Snowfall pauses. If a game runs in borderless fullscreen and you notice anything, press `Ctrl+Alt+S` before playing.

### Where are my settings stored?
`%APPDATA%\Snowfall\settings.json`. Logs are in `%LOCALAPPDATA%\Snowfall\logs\`.

### Is there a macOS or Linux version?
No. Snowfall is Windows-only (it is built directly on Win32/DWM APIs). A port would be a separate project.

## Roadmap

Shipped in 0.1.0:

- [x] Per-monitor click-through overlay with Per-Monitor DPI V2
- [x] Five effects with cross-fade switching
- [x] Occlusion-aware window ledges + taskbar, heightmap piles, slide-off
- [x] Rain splashes + lightning, leaf scatter, sakura rest/fade, fireworks bursts
- [x] Tray menu, intensity presets, pause, autostart, `Ctrl+Alt+S` pause hotkey, `Ctrl+Shift+F` enable hotkey, `Ctrl+Alt+D` quit hotkey
- [x] Settings window with effect, amount, frame-rate and behavior controls
- [x] Fullscreen/lock/battery pause, settings persistence, multi-monitor recovery

Planned / ideas:

- [ ] Code-signed builds and an optional installer
- [ ] Wallpaper gallery per season
- [ ] Playful extras: snowballs → snowman, a desk critter, decorated trees, taskbar snowplough
- [ ] Thunder sound for rain (opt-in)
- [ ] Auto-update channel

## Tech stack

- **Language:** Rust (2021 edition)
- **Windows APIs:** [`windows-sys`](https://crates.io/crates/windows-sys) 0.59 (Win32, GDI, DWM, Shell, Registry, Threading)
- **Rendering:** custom software rasteriser (premultiplied BGRA) presented with `UpdateLayeredWindow`
- **No** Electron, WebView, GPU runtime or background service
- **Tests:** 40+ unit/integration tests, all headless (`cargo test`)

## Contributing

Issues and pull requests are welcome.

- **Bug reports:** include your Windows version, display setup, effect and intensity, and steps to reproduce. Logs from `%LOCALAPPDATA%\Snowfall\logs\` help a lot.
- **Code:** fork, keep PRs focused, add a test for simulation changes, and run `cargo fmt`, `cargo clippy` and `cargo test` first.
- All contributions are MIT licensed.

## License

[MIT](LICENSE) © 2026 Dhruv

## Credits and disclaimer

Built and drawn by DhruvProgrammer. Inspired by cozy seasonal desktop toys, but an entirely original project: not affiliated with, endorsed by, or derived from any other app. All art is procedurally generated. Windows is a trademark of Microsoft Corporation.
