# Architecture

Snowfall is one Rust binary with a deliberately sharp split:

- **`src/sim`** - pure simulation. No Win32, no I/O, no wall clock. It receives window rectangles and a pointer position and produces particles and pile heightmaps. This is what the test suite drives.
- **`src/render`** - pure software rasteriser over a premultiplied BGRA buffer, plus procedurally generated sprites.
- **`src/platform`, `src/overlay`, `src/app`, `src/main.rs`** - the Windows shell: layered overlay windows, tray icon and menu, hotkey, registry autostart, power policy, message loop.

```
                 every frame (60 Hz)
 ┌─────────────┐   ┌────────────────────┐   ┌──────────────────────┐
 │ Window      │──▶│ World (pure sim)   │──▶│ Canvas per monitor   │
 │ tracker     │   │  ├ SurfaceMap      │   │  ├ piles             │
 │ (30 Hz)     │   │  ├ ParticlePool    │   │  ├ particles         │
 │ DWM bounds, │   │  └ EffectState     │   │  └ lightning tint    │
 │ Z-order     │   └────────────────────┘   └──────────┬───────────┘
 └─────────────┘                                       │
                                                    UpdateLayeredWindow
                                                       │
                                                layered HWNDs
```

## Coordinate spaces

- Everything is in **physical screen pixels** of the virtual desktop. Per-Monitor DPI Awareness V2 is set before any window is created, so no logical/physical mixing happens.
- Window rectangles come from `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` - the visible frame, not the invisible resize border `GetWindowRect` includes.
- One overlay window per monitor covers that monitor's full bounds; particles are drawn with a per-monitor offset and clipped by the canvas.

## Ledge discovery (occlusion)

Windows are enumerated with `EnumWindows`, which returns them **front to back**. For each candidate window (visible, not minimised, not cloaked, not a tool/shell window):

1. Its top edge is a horizontal interval `[left, right)` at `y = top`.
2. Every window *in front of it* whose rectangle vertically covers `y` contributes a cutting interval.
3. `subtract_intervals_into` yields the visible segments.
4. Windows whose top edge sits on a monitor's top border (maximised/fullscreen) are skipped.
5. Taskbars are added separately (top edge of a bottom taskbar).

Each surface keeps a **heightmap** with 4 px columns. Landing particles add height with a small kernel; heights diffuse and melt slowly. When a surface moves or disappears, its columns are converted into falling clump particles, and resting leaves/petals are released.

## Particle system

`ParticlePool` preallocates all slots and hands them out from a free list - spawning and killing never allocates. Effects update particles in place, collect deaths in a reusable scratch vector, and kill them after the loop so the pool is never borrowed twice. Randomness is a seeded xorshift64* generator, so the same seed and inputs reproduce the same weather exactly (covered by a determinism test).

## Effects

| Mode | Spawn | Motion | Interaction |
|---|---|---|---|
| Snow | above monitors, width-weighted | sway by depth layer | lands on ledges → pile; capped columns slide off |
| Rain | above monitors | fast streaks + wind | splash droplets + ring on ledges; lightning timer writes a global flash level |
| Leaves | above monitors | flutter, rotate, 3D-ish flip | rest on ledges; pointer within 70 px and moving scatters them |
| Sakura | above monitors | slow sway + spin | rest 30-90 s, fade out |
| Fireworks | bottom of monitors | shells rise with ember trails | burst into sphere/ring/willow star patterns with gravity |

A mode switch fades the overlay out (0.4 s), swaps the effect and clears particles/piles, then fades back in - never a hard cut.

## Overlay windows

```text
WS_POPUP
WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
```

- `WS_EX_TRANSPARENT` + `WS_EX_NOACTIVATE` make the window click-through and non-focusing; the app never installs hooks and never handles input.
- Rendering: a top-down 32-bit DIB section per monitor, drawn by the software canvas, pushed with `UpdateLayeredWindow` (premultiplied alpha).
- The topmost band is re-asserted every 2 s because other apps can steal it.
- `WM_DISPLAYCHANGE`, `WM_DPICHANGED` and `WM_SETTINGCHANGE` request a rebuild; monitors are also re-enumerated every 2 s for hot-plug.

## Message loop and pacing

A hidden message-only window owns the tray callback, the global hotkey and a **high-resolution waitable timer** (16 ms). `MsgWaitForMultipleObjectsEx` waits for either the timer or input, then the loop drains messages. Each tick computes `dt` from `QueryPerformanceCounter` and clamps it, so a hitch cannot launch a burst of particles.

Tray commands are not handled inside the window procedure: the callback only flips an `AtomicBool`, and the main loop shows the menu and mutates app state - no reentrancy, no shared mutable globals.

## Politeness

- Pause when `SHQueryUserNotificationState` reports a real fullscreen foreground window (verified against the actual foreground window rect), when the input desktop is unavailable (locked), or on battery if enabled.
- Below-normal process priority.
- No network, no telemetry, no screen capture, no hooks, no injection. The app reads window rectangles and the cursor position only.
- `settings.json` in `%APPDATA%\Snowfall` and an optional `HKCU` Run value are the only persistence.

## Resource strategy

- No third-party rendering or UI framework. The only runtime dependency is `windows-sys`.
- Sprites, tray icons and the exe icon are generated from math at startup/build time - the repository contains no binary art.
