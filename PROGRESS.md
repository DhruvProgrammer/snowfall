# PROGRESS

## Current phase: 3 of 5 (all five effects + polish shipped in v0.1.0)
## Done
- [x] Rust project skeleton, pure simulation crate + Win32 shell.
- [x] Per-monitor layered overlay windows: `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, `WS_POPUP`, Per-Monitor DPI V2.
- [x] Click-through verified: extended styles read back from the live HWND (`layered=true transparent=true topmost=true noactivate=true`), no input handling in the overlay at all.
- [x] 60 fps waitable-timer loop, below-normal priority, idle when empty.
- [x] Window tracker: DWM extended frame bounds, cloaked/minimised/tool/shell filtering, Z-order occlusion by interval subtraction.
- [x] Taskbar ledge (primary + secondary taskbars).
- [x] Heightmap piles per ledge with diffusion/melt, cap, slide-off on window move/close, resting-particle release.
- [x] Five effects: Snow, Rain (splash + lightning), Leaves (pointer broom), Sakura (long rest + fade), Fireworks (shells, sphere/ring/willow bursts, embers).
- [x] Mode cross-fade, intensity, wind, deterministic seeded RNG.
- [x] Tray icon + menu (mode, amount, pause, autostart, quit), per-mode generated icons.
- [x] Ctrl+Alt+S hotkey, persisted JSON settings, autostart via HKCU Run.
- [x] Pause on fullscreen foreground / locked session / battery, monitor hot-plug rebuild, topmost re-assertion.
- [x] Rotating file log, procedural sprites, procedural exe icon, 58 automated tests.
- [x] `v0.1.0` release build published as `snowfall.exe`.
- [x] Adversarial review pass: fixed packed-lane blend corruption, stale taskbar occluders, stacked-monitor taskbar detection, NaN `dt` poisoning, fireworks star lifetime, monitor-seam culling, mode re-select reset; added regression tests for each.
- [x] `Ctrl+Alt+D` quit hotkey alongside `Ctrl+Alt+S` pause (v0.1.1).
- [x] Settings window: custom-drawn Win32 panel (brand palette), effect picker, amount slider, fps segment, behavior toggles; live-applied through a command channel (v0.2.0).
- [x] `Ctrl+Alt+G` enable hotkey alongside pause/quit (originally Ctrl+Alt+F, then Ctrl+Shift+F, rebound in v0.2.4, made a toggle in v0.2.5); resuming also overrides the automatic power pause (v0.2.2).

## In progress
- [ ] Post-release hardening: review findings triage.

## Next
- Settings window (fps, wind, monitors, pause rules).
- Code signing + installer.
- Wallpaper gallery.
- Phase 4 play extras.

## Decisions & rationale
- 2026-12-09 Chose **Rust + windows-sys 0.59** (the user asked for Rust; the spec's C# recommendation is a suggestion). `windows-sys` is pinned to 0.59 because 0.60+ uses `windows-link` raw-dylib import libraries that fail to link with the MinGW (GNU) toolchain; 0.59 builds on both GNU and MSVC.
- 2026-12-09 Chose **CPU raster + UpdateLayeredWindow** over DirectComposition: no GPU device to lose on sleep/resume, far less unsafe COM code, and the measured cost is acceptable. Dirty-rect uploads were rejected after analysis (snow covers the whole screen every frame; `UpdateLayeredWindowIndirect` takes a single rect).
- 2026-12-09 Simulation is a **pure library** (`src/sim`) with zero Win32 calls so all weather logic is unit-testable headlessly.
- 2026-12-09 Procedural art only: soft-disc/crystal/leaf/petal/glow sprites generated at startup, exe icon generated in `build.rs`. No binary art assets.
- 2026-12-09 Window list is **polled at 30 Hz** instead of `SetWinEventHook`: simpler, no hook latency or callback reentrancy, and cheap enough.
- 2026-12-09 Embedded manifest/version resources were dropped: the ancient windres on this machine emits string resources that make the loader reject the exe. The icon is embedded and DPI awareness is set at runtime instead.

## Known issues / TODO
- Unsigned build: SmartScreen may warn on first run.
- CPU at 1080p/default snow is ~0.25-0.3 of one core on a 4-core VM (raster ~3 ms, layered-window push ~2 ms per frame). Scales down on many-core laptops; the D3D11+DirectComposition path would cut it further and is the main future perf item.
- Sakura rest duration is 30-90 s per the spec, so long sessions accumulate many resting petals (bounded by the 8192-particle pool).
- Settings window not implemented; `fps`, `wind` and pause rules are editable in `settings.json` only.
- Wallpapers, Phase 4 play extras, installer, auto-update and licensing are not implemented (documented in the README roadmap).

## Measurements
(1920x1080, 4 logical cores, Windows 11, release build)
- Binary: 820 KB. Working set: 23.8 MB.
- Frame loop: 58-60 fps average; simulation 0.07-0.16 ms/frame; raster ~3 ms/frame; layered-window push ~2-5 ms/frame.
- CPU while snowing at default: ~29% of one core (~7% of 4 cores); ~0% when paused.
- Paused/idle: no redraw, message loop asleep.
- All 43 tests pass (`cargo test`), no warnings.

## How to build / run / test
```
cargo build --release        # target\release\snowfall.exe
cargo run -- --smoke 5 --no-pause   # run 5 s then exit (testing)
cargo test                   # headless simulation tests
cargo run --release --example preview   # render preview_<mode>.png frames
```
