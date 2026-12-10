# Changelog

All notable changes to Snowfall are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/) and the project uses [Semantic Versioning](https://semver.org/).

## [0.2.5] - 2026-12-10

### Changed

- `Ctrl+Alt+G` now **toggles** the weather (pause/resume). It previously only resumed, so it appeared to do nothing while the weather was already running. Resuming still overrides the automatic fullscreen/battery pause.

## [0.2.4] - 2026-12-10

### Changed

- The enable hotkey is now **`Ctrl+Alt+G`** (was `Ctrl+Shift+F`). Pause stays `Ctrl+Alt+S`, quit stays `Ctrl+Alt+D`.

## [0.2.3] - 2026-12-10

### Changed

- The enable hotkey is now **`Ctrl+Shift+F`** (was `Ctrl+Alt+F`). Pause stays `Ctrl+Alt+S`, quit stays `Ctrl+Alt+D`.

## [0.2.2] - 2026-12-10

### Changed

- `Ctrl+Alt+F` now also overrides the automatic pause (fullscreen app, battery, display off) for the rest of the run, so it reliably brings the weather back when the power policy is what paused it.

## [0.2.1] - 2026-12-10

### Added

- `Ctrl+Alt+F` global hotkey to enable/resume the weather (alongside `Ctrl+Alt+S` pause and `Ctrl+Alt+D` quit).

## [0.2.0] - 2026-12-10

### Added

- **Settings window**: a custom-drawn control panel (tray menu -> Settings...) with effect picker, amount slider, 30/60 fps choice and behavior toggles (paused, start with Windows, pause on fullscreen apps, pause on battery). Changes apply live and persist.
- `--open-settings` command line flag to open the window at launch.

### Notes

- The window is a normal window (never topmost over other apps), Per-Monitor DPI aware, and closes back to the tray.

## [0.1.1] - 2026-12-10

### Added

- `Ctrl+Alt+D` global hotkey to quit Snowfall (`Ctrl+Alt+S` still toggles pause).

### Fixed

- Packed-lane rounding in the alpha blender could bleed colour between channels on overlapping semi-transparent pixels.
- Taskbar ledge could be cut by stale occluder data and was missing on vertically stacked monitor layouts.
- A non-finite frame delta could permanently freeze the simulation; fireworks stars started dimmer than intended; sprites popped at monitor seams; re-selecting the current mode during a fade reset all particles.

## [0.1.0] - 2026-12-09

First public release.

### Added

- Five seasonal effects: **Snow**, **Rain**, **Leaves**, **Sakura**, **Fireworks**, switchable from the tray menu with a soft cross-fade.
- Per-monitor, click-through, always-on-top overlay windows (layered, non-activating, tool windows) with Per-Monitor DPI Awareness V2.
- Window-aware weather: DWM extended frame bounds, cloaked/minimised filtering and Z-order occlusion; snow, leaves and petals accumulate on visible window tops and the taskbar.
- Heightmap pile accumulation with diffusion, a height cap, slide-off when windows move/resize/close, and released resting particles.
- Rain splashes and lightning flashes; pointer-scattered leaf piles; sakura petals that rest and fade; fireworks shells with sphere, ring and willow bursts plus ember trails.
- System tray icon and menu: effect picker, amount presets (25%-200%), pause, start with Windows, quit. Tray glyph changes with the effect.
- Global `Ctrl+Alt+S` pause hotkey.
- Persistent settings in `%APPDATA%\Snowfall\settings.json`; rotating logs in `%LOCALAPPDATA%\Snowfall\logs`.
- Automatic pause for fullscreen apps, locked sessions and (optionally) battery power; below-normal process priority.
- Multi-monitor hot-plug recovery, topmost re-assertion and display/DPI change handling.
- Procedural art only: sprites, tray icons and the exe icon are generated from code.
- 43 automated tests covering geometry, particle pools, ledges/occlusion, pile behaviour, all five effects, mode switching, determinism, stress and degenerate inputs.

### Notes

- The Windows build is unsigned; SmartScreen may warn on first run.
- Wallpapers, the settings window, Phase 4 play extras, installer and auto-update are not included in this release.

[0.1.0]: https://github.com/DhruvProgrammer/snowfall/releases/tag/v0.1.0
