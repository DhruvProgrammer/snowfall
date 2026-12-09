# Snowfall — Requirements

| Field | Value |
|---|---|
| Product | **Snowfall** — animated seasonal weather overlay for Windows 10/11 |
| Implementation | **Rust** (MSVC toolchain, x86_64-pc-windows-msvc) |
| Source spec | Windows Desktop Weather Overlay build spec (inferred from Snowora's public marketing page) |
| Repo | `c-users-mr-pc-desktop-jambot` |
| Status | Requirements baseline; phase-gated implementation |
| Rule | Original product. No Snowora name, logo, artwork, copy text or videos. |

## How to read this document

- Requirement IDs (`P1-01`, `P2-03`, …) are stable. Cite them in commit messages, tests and `PROGRESS.md`.
- **Must** = the phase cannot be declared done without it. **Should** = expected; may be deferred only with a logged reason. **Optional** = build if time allows.
- The whole P4 extras set is optional per the spec; `P4-01` is **Must if any P4 extra ships**.
- Acceptance criteria are observable checks, not "looks nice".
- No requirement may be satisfied by adding network access, screen capture, telemetry or input capture. See §4.
- Reference measurements use a mid-range laptop (4–8 core CPU, 16 GB RAM, 1080p single monitor) unless stated.

### Interpretations of ambiguous spec points

- **I1** Phase 1 tray menu contains only Pause/Resume and Quit; the full menu arrives in P3.
- **I2** Taskbar MVP supports the primary bottom taskbar. Secondary taskbars are handled if cheap; left/right/top taskbars must degrade gracefully, never crash.
- **I3** Native Win32 menus cannot host a slider. "Intensity slider" may be discrete menu entries or a small popup slider in P3; the 0.1×–2× range and live effect are required either way.
- **I4** Thunder audio is optional and off by default; the lightning flash is required.
- **I5** Auto-update requires network access and therefore conflicts with the default no-network rule. It is out of scope unless the user explicitly approves network use.
- **I6** The settings window is optional; the tray menu is the primary UI.
- **I7** The `<3% CPU` target is measured for the P1 snow case on the reference machine. Multi-monitor/4K may exceed it; numbers must be measured and reported, not assumed.
- **I8** Licensing is optional and, if built, must verify offline; no network requirement.
- **I9** "Once a day" for the holiday visitor uses the local system date and local state only.

---

## 1. Requirements checklist

### P1 — MVP: overlay + falling snow

**Phase exit:** snow falls over every monitor, clicks pass through, CPU is measured under budget, and all P1 Must items pass.

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| P1-01 | Reproducible build | Must | Clean checkout builds with one documented command (`cargo build --release`); pinned toolchain; `cargo clippy -- -D warnings` and `cargo test` pass; no warnings. |
| P1-02 | Per-monitor overlay windows | Must | On an N-monitor setup, exactly N borderless overlays exist, each covering its monitor's full physical-pixel bounds; none appear in the taskbar or Alt-Tab. |
| P1-03 | Click-through, non-activating overlay | Must | While running: clicking a desktop icon, typing in Notepad and dragging an underlying window all work; overlay never becomes foreground (`GetForegroundWindow` unchanged); cursor never changes to the overlay's. |
| P1-04 | Topmost tool window | Must | Overlay draws above normal windows; `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE` set; another topmost window cannot permanently cover it (re-assert within ~2 s). |
| P1-05 | Per-pixel transparency | Must | Only particles are visible; desktop is fully visible between them; no opaque background or dark halos (premultiplied alpha checked on a checkerboard background). |
| P1-06 | Per-Monitor DPI Awareness V2 | Must | Manifest declares PMv2. On mixed 100%/150% monitors, overlay bounds equal monitor bounds and a flake at a known logical coordinate lands on the expected physical pixel; no offset after `WM_DPICHANGED`. |
| P1-07 | Fixed-step 60 Hz loop | Must | High-resolution timer pacing (not `Sleep` loop); `dt` clamped to ≤ 1/30 s; an injected 500 ms hitch does not teleport particles; measured p95 frame time ≤ 20 ms at the 60 fps target. |
| P1-08 | Snow effect basics | Must | ≥ 1,000 flakes at default intensity; 3 parallax layers; sinusoidal sway; size and speed correlate with depth; flakes respawn at the top; particle count does not drift over 10 minutes. |
| P1-09 | Tray icon with Pause/Resume and Quit | Must | Tray icon visible; Pause stops simulation and rendering (CPU near idle); Resume continues; Quit terminates the process with no ghost tray icon and no leftover overlay. |
| P1-10 | CPU budget | Must | 60 s steady state: snow at 1,000 flakes averages < 3% CPU; paused < 0.5%; measured with `GetProcessTimes` and recorded in `PROGRESS.md`. |
| P1-11 | Zero per-frame heap allocations | Must | Counting allocator in debug/test builds reports 0 allocations across 600 post-warm-up frames for simulation + render + tracker stubs. |
| P1-12 | Simulation purity and tests | Must | Simulation crate has no Win32 dependency and no I/O; `cargo test` covers particle spawn, update, wrap and runs headless without a display. |
| P1-13 | Crash containment | Must | An injected failure (e.g. `UpdateLayeredWindow` error) is logged and the overlay is rebuilt or disabled without terminating the app; no panic crosses the frame boundary. |
| P1-14 | Single instance | Should | A second launch exits (or focuses the first instance's UI) without creating a second tray icon or overlay set. |

### P2 — Real-window interaction

**Phase exit:** snow rests only on visible window tops and the taskbar, and falls when windows move, minimise or close.

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| P2-01 | Window enumeration and filters | Must | Only visible, non-minimised, non-cloaked top-level windows produce ledges; own overlays, tool windows (unless `WS_EX_APPWINDOW`), zero-size windows and configured ignore-list windows are excluded; verified with the debug list. |
| P2-02 | DWM true bounds | Must | Uses `DWMWA_EXTENDED_FRAME_BOUNDS`, not `GetWindowRect`. For Win10/11 windows with invisible resize borders and rounded corners, accumulation rests on the visible top edge (±1 px). |
| P2-03 | Occlusion-aware ledges | Must | Top-edge segments are computed by 1-D interval subtraction in Z-order. A fully covered window yields no ledge; a partially covered one yields only exposed segments. Unit tests cover disjoint, containing, contained, adjacent and equal intervals. |
| P2-04 | Taskbar ledge | Must | Snow accumulates on the top edge of the primary bottom taskbar; secondary taskbars are included when present; auto-hide, vertical and top taskbars do not crash and are handled or explicitly ignored per I2. |
| P2-05 | Heightmap accumulation | Must | Pile is a heightmap at ~4 px spacing, smoothed and capped at 12–20 px (configurable); a landing particle raises nearby columns; heights diffuse over time; pile renders as a smooth path with a top highlight. |
| P2-06 | Slide-off on window move | Must | Moving a window shifts its pile with it; a fast drag converts pile columns into falling particles; after one frame no pile remains at the old rectangle. |
| P2-07 | Release on close/minimise | Must | Closing or minimising a window releases its whole pile as falling particles within one frame; HWND reuse cannot resurrect a stale pile. |
| P2-08 | Screen-top suppression | Must | Maximised windows and fullscreen apps produce no ledge at `y ≤ monitor.top + 4 px`; no pile forms behind the taskbar. |
| P2-09 | Change detection without allocation | Must | Per-HWND snapshot diff with reused buffers; zero heap allocations in the tracker's steady state; stale entries pruned; tracker cost measured and reported. |
| P2-10 | Debug overlay | Should | Dev toggle draws FPS, particle count, ledge count and red ledge outlines; off by default in release builds. |
| P2-11 | Monitor clipping / spanning windows | Must | A window spanning monitors yields per-monitor segments clipped to each monitor; a half-off-screen window does not panic and piles only on its visible portion. |
| P2-12 | Simulation tests for P2 | Must | Unit tests cover landing, slide-off, Z-order interval subtraction and heightmap smoothing/diffusion; a headless benchmark runs in CI. |

### P3 — All five effects + polish

**Phase exit:** all effects work, switch with a cross-fade, settings persist, and the app pauses politely.

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| P3-01 | Rain | Must | Streaks at 600–1,200 px/s; impact on ledge/taskbar spawns 3–6 splash particles plus an expanding ring; lightning every 20–60 s with an 80–150 ms ease-out flash; no more than one flash per 20 s; no rapid strobing. |
| P3-02 | Leaves | Must | Flutter and rotation; 4–5 autumn colours; leaves rest on ledges; a pointer within ~60 px and moving applies an impulse away from the cursor; a stationary pointer does nothing. |
| P3-03 | Sakura | Must | Slow sway and spin; petals rest 30–90 s then fade; pink 5-lobed shape; no abrupt disappearance. |
| P3-04 | Fireworks | Must | Shells rise from the bottom third, burst into 60–120 stars at apex, gravity + trails, fade to embers, additive blending, ≥ 3 burst patterns; global particle cap enforced. |
| P3-05 | Mode switching with cross-fade | Must | Selecting a mode cross-fades over ~1 s; the old effect drains fully; 10 rapid switches in 2 s do not leak particles or crash. |
| P3-06 | Full tray menu | Must | Five modes with an active checkmark, intensity, pause/resume, wallpapers, settings, start-with-Windows and quit; no dead items; menu state matches persisted settings. |
| P3-07 | Intensity | Must | 0.1×–2× scales spawn rate live and persists; particle cap still respected at 2×. |
| P3-08 | Settings persistence | Must | Tunables persist in `%APPDATA%\Snowfall\settings.json`; corrupt or partial files fall back to defaults without crashing; writes are atomic; a crash does not lose the previous good file. |
| P3-09 | Pause policy | Must | Pauses when a fullscreen app is foreground (`SHQueryUserNotificationState`), the session is locked, the display is off, or the system is sleeping; resumes after; never draws over exclusive fullscreen; never steals focus. |
| P3-10 | Start with Windows | Must | Toggle adds/removes only Snowfall's own `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value; off by default; no admin required. |
| P3-11 | Global hotkey | Should | `Ctrl+Alt+S` toggles pause/resume; a registration conflict logs a warning and does not crash. |
| P3-12 | Multi-monitor hot-plug | Must | Plug/unplug/change resolution/change scale rebuilds overlays and ledges; no orphan windows; particles clamped; no crash; verified with real or simulated `WM_DISPLAYCHANGE`. |
| P3-13 | 30/60 fps option | Should | Setting applies without a crash; simulation stays fixed-step; 30 fps visibly halves render work. |
| P3-14 | Settings window | Optional | If shipped: a small normal window, never topmost over the overlay, exposing the options in spec §5.3; closing returns to tray-only operation. |
| P3-15 | Structured rotating logs | Should | Rolling logs in `%LOCALAPPDATA%\Snowfall\logs`; no per-frame spam; errors include Win32/HRESULT code and context; no user content. |
| P3-16 | Mode-switch memory stability | Must | 100 mode switches keep RSS growth ≤ 5 MB and the particle count bounded. |

### P4 — Play extras and wallpapers

**Phase exit:** interactive mode is safe (clicks pass through everywhere else), and every shipped extra is optional and independently disableable. Extras are optional per the spec.

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| P4-01 | Hover-toggle interactive mode | Must if any P4 extra ships | Overlay is click-through by default. Only while the cursor is inside an interactive sprite's hitbox is `WS_EX_TRANSPARENT` removed, on that monitor only. Leaving the hitbox, Alt-Tab, lock or quit restores it within one frame. Clicks outside hitboxes always pass through. |
| P4-02 | Snowballs and snowman | Optional | Grab a clump from a pile, throw with velocity, collide and stack; three stacked snowballs form a snowman; inactive when click-through. |
| P4-03 | Critter | Optional | Walks along the screen bottom, faces the pointer and reacts to petting; at most one instance; never blocks clicks outside its hitbox. |
| P4-04 | Holiday visitor | Optional | At most once per local calendar day; sleigh fly-by leaves a gift; state stored locally; no network. |
| P4-05 | Christmas trees | Optional | Up to 3 draggable decorated trees; positions persist; small hitboxes. |
| P4-06 | Snowplough | Optional | Clears the taskbar pile while driving; pile height decreases; simulation stays consistent. |
| P4-07 | Slingshot mini-game | Optional | Hit bells to trigger the visitor; score is local only; no network. |
| P4-08 | Wallpaper gallery | Optional | 3–5 original or properly licensed images per season; applies to all monitors only on explicit click; previous wallpaper is saved and restorable; no automatic change. |

### P5 — Ship

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| P5-01 | Installer | Must | Per-user install and uninstall without admin; installs binary and assets; uninstall removes the app and leaves user settings unless the user opts out; upgrade over an existing install works. |
| P5-02 | Code signing | Should | Binary and installer signed; SmartScreen no longer shows "unknown publisher"; no AV detections on major engines (documented exceptions only). |
| P5-03 | Auto-update | Optional (network-gated) | Off by default; only with explicit user opt-in and documented network use; signed manifest; never silently phones home. |
| P5-04 | Licensing | Optional | Offline Ed25519 key verification; no network required; invalid key is non-destructive; no machine data leaves the machine. |
| P5-05 | 24-hour soak | Must | 24 h run: RSS growth ≤ 5%, GDI/USER handles flat, CPU within budget, survives sleep/resume and a display change, no crash; results recorded in `PROGRESS.md`. |
| P5-06 | Documentation | Should | README covers build, run, test and install; `PROGRESS.md` is current; no secrets or machine-specific paths committed. |

### Phase gates

| Gate | Allowed to start when |
|---|---|
| P2 | Every P1 **Must** item verified with evidence in `PROGRESS.md`; CPU and click-through evidence recorded. |
| P3 | Every P2 **Must** item verified; pile slide-off demonstrated. |
| P4 | Every P3 **Must** item verified; pause policy demonstrated with a fullscreen app. |
| P5 | Every P4 **Must** item (only `P4-01` if extras ship) verified; 24 h soak scheduled. |

Optional items may be pulled forward only after the current phase's Must items are green.

---

## 2. Rust mapping

### 2.1 Workspace and toolchain

- Stable Rust, edition 2021 or 2024, target `x86_64-pc-windows-msvc`; pin with `rust-toolchain.toml`.
- Cargo workspace with three crates to make the purity rule a compiler-enforced boundary:
  - `snowfall-sim` — pure simulation, no `windows` dependency, no I/O, no clock. `#![forbid(unsafe_code)]`.
  - `snowfall-platform` — all Win32/COM/unsafe code, RAII handle wrappers, `// SAFETY:` comments.
  - `snowfall-app` — binary: message loop, tray, settings, wiring, effects.
- Release profile: LTO, `codegen-units = 1`, `panic = "unwind"` (needed for frame-boundary containment); `#![windows_subsystem = "windows"]`.
- `rustfmt` + `clippy -D warnings` replace `dotnet format` and analyzers.

### 2.2 Win32 bindings

- `windows-sys` for flat APIs (`CreateWindowExW`, `EnumWindows`, `DwmGetWindowAttribute`, `GetCursorPos`, `RegisterHotKey`, registry).
- `windows` crate for COM (`IDesktopWallpaper`) and the optional GPU path (`ID3D11Device`, `IDXGISwapChain1`, `IDCompositionDevice`). The two crates can coexist.
- `CsWin32`/`Vortice.Windows` have no direct equivalent; `windows-sys` is the hand-written P/Invoke equivalent and `windows` is the COM wrapper equivalent.
- Wrap `HWND`, `HDC`, `HBITMAP`, `HANDLE`, `HMENU` in owning types with `Drop`; never leak GDI/USER objects.
- No `winit`/`tao`: toolkits fight layered-window transparency and click-through. Create the overlay with raw Win32.

### 2.3 Overlay window and rendering

- `WS_POPUP` + `WS_EX_LAYERED`, `WS_EX_TRANSPARENT`, `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`; Per-Monitor V2 manifest embedded via `embed-manifest` or `embed-resource`.
- **Default path (P1): CPU raster + `UpdateLayeredWindow`.**
  - Raster with `tiny-skia` into a premultiplied RGBA `Pixmap`.
  - Swizzle RGBA → BGRA (Windows expects BGRA premultiplied) with `bytemuck`; do it in the same buffer.
  - Blit into a top-down 32-bpp `CreateDIBSection` selected into a memory DC; present with `UpdateLayeredWindow` or `UpdateLayeredWindowIndirect` using `prcDirty` for dirty-rect upload.
  - Track the dirty bounding box of changed pixels; fall back to full-frame upload if the box is large.
- **Optional GPU path (only if measurements require it):** D3D11 + DXGI flip-model swap chain with `DXGI_ALPHA_MODE_PREMULTIPLIED` + DirectComposition visual on the HWND. This is the spec's Direct2D/DComp recommendation translated; it is significantly more code in Rust than the Vortice samples and must be a time-boxed spike, not a P1 dependency.
- Frame pacing: high-resolution waitable timer (`CreateWaitableTimerExW` with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) plus `MsgWaitForMultipleObjectsEx` in the message loop. Do not use a `Sleep` loop and do not change the global timer resolution with `timeBeginPeriod`.
- Re-assert topmost with `SetWindowPos(HWND_TOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`. Never call `SetForegroundWindow`.
- Handle `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, `WM_POWERBROADCAST`, `WM_WTSSESSION_CHANGE`, `WM_SETTINGCHANGE`.

### 2.4 Window, monitor and pointer tracking

- `EnumWindows`, `IsWindowVisible`, `IsIconic`, `GetWindowLongPtrW`, `DwmGetWindowAttribute` (`DWMWA_EXTENDED_FRAME_BOUNDS`, `DWMWA_CLOAKED`), `FindWindowW("Shell_TrayWnd")` / `"Shell_SecondaryTrayWnd"`, `EnumDisplayMonitors`, `GetMonitorInfoW`, `GetDpiForMonitor`, `GetCursorPos`, `SHQueryUserNotificationState`.
- Poll window rects at ~30 Hz, not every frame; reuse `Vec` capacity and a generation-tagged slab keyed by HWND (avoid `HashMap` insertions in the frame path).
- Occlusion is a pure function in `snowfall-sim`: Z-ordered rects in, exposed top-edge segments out; property-tested with `proptest`.
- Clip all ledge segments to monitor physical-pixel bounds; use one coordinate space (physical pixels) everywhere.
- DWM calls are per-window and not free; measure the tracker and cache the last-known rect until a change is observed.

### 2.5 Simulation

- `snowfall-sim` receives `FrameInput { dt, pointer, pointer_velocity, ledges, viewport }` and returns draw commands; no Win32, no wall clock, no RNG state from the OS.
- Struct-of-arrays particle pool with fixed capacity and a free list; `Vec::with_capacity`, `clear()`, never reallocate in the frame loop. 1,000–3,000 particles.
- `rand` + `SmallRng`, seeded deterministically in tests.
- Fixed-timestep accumulator with `dt` clamp; simulation at 60 Hz regardless of the render rate.
- Heightmap per ledge (`Vec<f32>`, ~4 px spacing) with a diffusion pass; convert to a smooth path for `tiny-skia`.
- `WeatherEffect` trait for `update`/`emit`/`draw`; static dispatch per effect, no per-particle dynamic dispatch.
- Tests: landing, slide-off, interval subtraction, smoothing, mode-transition drain. `criterion` for the headless benchmark.
- Golden-image tests for pile/particle raster output (hash the pixmap) to catch visual regressions without a display.

### 2.6 Tray, settings and UI

- Tray: `tray-icon` + `muda` (Shell_NotifyIcon under the hood) or raw `Shell_NotifyIconW` + `CreatePopupMenuW`. Icons are original monochrome glyphs with light/dark variants.
- Native menus cannot host a slider; use discrete intensity items or a small popup slider window (see I3).
- Settings: `serde` + `serde_json`; `directories` for `%APPDATA%\Snowfall\settings.json`; atomic write via temp file + rename; schema version field; defaults on parse failure.
- Optional settings window: `egui`/`eframe` is the fastest path but pulls a GPU context; a native dialog or egui-only-when-open is acceptable. It must never be topmost over the overlay.
- Single instance: named mutex (`CreateMutexW`) plus an activate message to the first instance.

### 2.7 Power, autostart, hotkey

- Autostart: `windows-registry` or `winreg` writing only the app's own `HKCU\...\Run` value; remove on disable.
- Hotkey: `RegisterHotKey` + `WM_HOTKEY`; unregister on exit.
- Pause inputs: `SHQueryUserNotificationState` plus a foreground-window-covers-monitor fallback for borderless fullscreen; `WTSRegisterSessionNotification` for lock; `RegisterPowerSettingNotification` for display state; `GetSystemPowerStatus().SystemStatusFlag` for battery saver; `WM_POWERBROADCAST` for suspend/resume.
- `SetPriorityClass(..., BELOW_NORMAL_PRIORITY_CLASS)`.

### 2.8 Wallpapers (P4)

- `IDesktopWallpaper` COM via the `windows` crate: `CoInitializeEx` on the UI thread, `GetWallpaper` to remember the previous image, `SetWallpaper` per monitor, restore on request. `SystemParametersInfoW(SPI_SETDESKWALLPAPER)` fallback.
- Only on explicit user click; record image licences in the asset folder.

### 2.9 Logging, diagnostics and testing

- `tracing` + `tracing-appender` rolling daily file logs in `%LOCALAPPDATA%\Snowfall\logs`; panic hook; no per-frame logging.
- Debug overlay text drawn with GDI `TextOutW` into the memory DC (debug only, no runtime font dependency).
- Allocation audit with `stats_alloc` or a custom counting global allocator in debug/test builds.
- Handle audit with `GetGuiResources(GR_GDIOBJECTS / GR_USEROBJECTS)` during the soak test.
- `cargo test`, `cargo clippy`, `cargo fmt --check`; optional `cargo llvm-cov`.
- Manual test matrix for DPI, multi-monitor, fullscreen, lock, RDP, sleep/resume, taskbar orientations.

### 2.10 Packaging

- Inno Setup per-user installer (no admin). MSIX is possible but needs package identity and signing, and is heavier for Rust than for .NET.
- Sign with `signtool` and an EV/Azure Trusted Signing certificate; SmartScreen reputation is earned over time.
- Auto-update (`self_update`) is network-gated and out of scope by default. Licensing (`ed25519-dalek`) is optional and offline.

### 2.11 Where the .NET recommendation does not translate 1:1

| Spec area | .NET suggestion | Rust mapping | 1:1? |
|---|---|---|---|
| Language/runtime | C# on .NET 8 | Rust stable, MSVC, no GC | No — explicit product decision |
| Win32 interop | CsWin32 / P/Invoke | `windows-sys` (+ `windows` for COM) | ~ Equivalent, more manual |
| Rendering | Direct2D + DComp, or SkiaSharp | `tiny-skia` + `UpdateLayeredWindow`; optional D3D11 + DComp | ~ Same options, different crates |
| Tray icon | NotifyIcon / H.NotifyIcon | `tray-icon` + `muda`, or raw `Shell_NotifyIcon` | ~ |
| Settings UI | WPF / WinUI 3 | `egui`/`eframe` or native dialog (optional) | No — no WPF/WinUI |
| Settings data | JSON | `serde_json` | Yes |
| Memory | GC | Manual pooling; zero-alloc audits | No — must be proven, not assumed |
| Nullability | Nullable reference types | `Option`/`Result` | No |
| Formatting | `dotnet format` | `rustfmt` + `clippy` | ~ |
| Tests | xUnit/NUnit | `cargo test` + `proptest`/`approx` | ~ |
| Packaging | MSIX / Inno Setup | Inno Setup / WiX | ~ MSIX is harder |
| Hooks | `SetWindowsHookEx` | Same Win32 API, but avoid in shipped build | Yes |

---

## 3. Risk register (top 10)

| ID | Risk | Likelihood | Impact | Mitigation / early warning |
|---|---|---|---|---|
| R1 | CPU budget missed: full-monitor CPU raster at 60 fps on 4K/multi-monitor exceeds 3% | High | High | Dirty-rect ULW uploads, particle caps, 30 fps option, profile from P1. Escalate to the D3D11/DComp path only if measured. Watch: p95 frame > 16.7 ms or CPU > 3% at 1,000 flakes. |
| R2 | Click-through regression: overlay blocks input or activates | Medium | High | Never remove `WS_EX_TRANSPARENT` except over interactive hitboxes; watchdog restores it; click-through smoke test every phase. Watch: a desktop icon or Notepad cannot be clicked. |
| R3 | Topmost/focus/fullscreen conflicts | Medium | Medium | Re-assert topmost, never activate, pause on fullscreen, test with a game and the taskbar. Watch: overlay behind a window or stealing focus. |
| R4 | Window tracking wrong or slow: DWM bounds, cloaked/UWP windows, per-window cost | High | Medium | Filters, debug list, 30 Hz polling, cached rects, measured cost. Watch: snow floats above title bars or piles on invisible windows. |
| R5 | Pile state desync: floating piles, stale HWND reuse | Medium | Medium | Generation IDs per window, full rebuild on display change, move/close tests, debug outlines. Watch: a pile remains after its window closes. |
| R6 | 24 h leak: GDI/USER handles, DIB sections, COM references | Medium | High | RAII wrappers, reused DIB, zero-alloc audit, handle counters, soak test starting at P1. Watch: GDI object count climbs in Task Manager. |
| R7 | DPI/multi-monitor coordinate bugs: mixed scaling, RDP, hot-plug | Medium | High | One physical-pixel space, PMv2 manifest, rebuild on `WM_DPICHANGED`/`WM_DISPLAYCHANGE`, test 100/150/200% and RDP. Watch: flakes offset from title bars on a scaled monitor. |
| R8 | Interactive mode (P4) eats clicks or activates the overlay | Medium | High | Pixel-accurate small hitboxes, hover timer, restore on leave/focus loss/lock, ship extras off by default. Watch: a click near a sprite is swallowed. |
| R9 | AV/SmartScreen false positive or unknown-publisher block | Medium | High | No hooks/injection, per-user install, code signing, submit to Microsoft, transparent behaviour. Watch: Defender quarantine or SmartScreen block. |
| R10 | Sleep/resume/display change/device loss crashes or leaves a blank overlay | Medium | Medium | Handle `WM_POWERBROADCAST`, `WM_DISPLAYCHANGE`, `WM_DPICHANGED`; recreate resources; no GPU device in P1; test suspend/resume and RDP. Watch: overlay blank after resume. |

---

## 4. Non-goals and hard prohibitions

### 4.1 Non-goals (product scope)

- **Not a weather service client.** No location access, no forecast API, no network weather data. Snowfall is a decorative overlay.
- **Not a screen capture or recording tool.**
- **Not an input remapper, accessibility tool or macro utility.**
- **Not a shell/taskbar replacement or system utility.**
- **Not a Snowora clone or rebrand.** Original name, original art, original copy.
- **Not cross-platform.** Windows 10/11 only.
- **No telemetry, analytics or crash uploads.**
- **No mandatory licensing.** Licensing is optional only if the app is sold.

### 4.2 Must never happen (hard prohibitions)

| ID | Prohibited behaviour | Why | Enforcement / verification |
|---|---|---|---|
| H1 | Screen capture or recording: `BitBlt` from the screen DC, DXGI Desktop Duplication, Windows Graphics Capture, `PrintWindow`, screenshot APIs | Privacy and the spec's core promise | Platform-crate API allowlist; code review; no capture crates in the dependency graph |
| H2 | Reading other windows' contents: window text, accessibility trees, OCR, clipboard | Only rectangles and cursor position may be read | API allowlist; no `GetWindowText`, `WM_GETTEXT`, UI Automation, clipboard calls on foreign windows |
| H3 | Keylogging or input capture: `WH_KEYBOARD_LL`, raw input, clipboard monitoring | Malware-like behaviour | No global hooks in the shipped build; pointer position via `GetCursorPos` only |
| H4 | Injection or hooking: `SetWindowsHookEx` in production, `WriteProcessMemory`, `CreateRemoteThread`, DLL injection, API patching | Modifies other processes | No such APIs in `snowfall-platform`; review every `unsafe` block |
| H5 | Stealth or evasion: hiding from Task Manager, masquerading, disabling Defender/AV, unsigned drivers | Must behave like a normal app | Normal process, normal window, signed binary; no driver/service |
| H6 | Network access in the default build: HTTP, DNS, telemetry, update checks, weather or licence servers | Spec default: no network, no data collection | No network crates in default features; verify with a firewall/Procmon run; optional updater/licensing only with explicit consent |
| H7 | Data collection: machine IDs, usage stats, fingerprints, log uploads | Privacy | Local settings/logs only; logs contain no user content; no analytics dependency |
| H8 | Persistence beyond consent: services, drivers, scheduled tasks, startup folder, WMI subscriptions, shell extensions | Respect the user's machine | Only the app's own `HKCU\...\Run` value (user toggle) and its own settings files |
| H9 | Privilege or system modification: admin requirement, UAC elevation, driver/service install, system-wide settings changes | Must be a harmless decoration | Per-user installer; wallpaper changes only on explicit click, with restore |
| H10 | Blocking input: capturing clicks/keys outside interactive hitboxes, becoming foreground | The overlay must never get in the way | `WS_EX_TRANSPARENT` by default; watchdog restore; hitboxes only; test click-through every phase |
| H11 | Copying Snowora branding or assets: name, logo, artwork, copy, videos | Original product requirement | Original assets with licences recorded; review before ship |
| H12 | Resource abuse: mining, spinning when paused or empty, ignoring battery/fullscreen | Politeness | Below-normal priority; pause policy; idle when no particles |
| H13 | Filesystem overreach: writing outside `%APPDATA%\Snowfall`, `%LOCALAPPDATA%\Snowfall` and the install directory; deleting user files | Safety | Path constants only; uninstall leaves user data unless opted out |
| H14 | Changing the wallpaper without an explicit click, or without saving the previous one | User control | `IDesktopWallpaper` only from the gallery action; "Restore" always available |

---

## 5. Traceability to the source spec's phase gates

| Source spec "Done when" | Requirement IDs |
|---|---|
| P1: snow falls over everything, CPU < 3%, clicks pass through | P1-02 … P1-10 |
| P2: snow rests on visible title bars only, falls when windows move or close | P2-01 … P2-09, P2-11 |
| P3: all effects, switching, persistence, pause, autostart, hotkey, hot-plug | P3-01 … P3-13, P3-16 |
| P4: interactive mode, extras, wallpapers | P4-01 … P4-08 |
| P5: installer, signing, update, licensing | P5-01 … P5-06 |
| Edge-case checklist (spec §9) | P1-06, P1-13, P2-04, P2-11, P3-09, P3-12, P5-05, R6, R7, R10 |
