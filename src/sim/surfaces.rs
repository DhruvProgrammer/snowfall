//! Window ledges and pile accumulation.
//!
//! Every visible top-level window contributes its top edge as a "surface"
//! that particles can land on. Segments of an edge hidden behind windows in
//! front of it are subtracted (occlusion), and each surface owns a heightmap
//! that accumulates snow / leaves / petals.

use super::geom::{subtract_intervals_into, Rect};

/// Horizontal resolution of a pile heightmap, in pixels.
pub const COL_W: f32 = 4.0;
/// Maximum pile height above a ledge, in pixels.
pub const PILE_CAP: f32 = 18.0;
/// Surface ids for taskbars start here; window ids are HWND values.
pub const TASKBAR_ID_BASE: u64 = 0xFFFF_0000_0000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Window,
    Taskbar,
}

/// A top-level window as seen by the platform layer.
#[derive(Clone, Copy, Debug)]
pub struct TrackedWindow {
    pub id: u64,
    /// True visible bounds (DWM extended frame bounds), physical pixels.
    pub rect: Rect,
    /// Whether this window may carry a snow ledge (tool windows, overlays
    /// and other non-user-facing windows are tracked only for occlusion).
    pub ledge_eligible: bool,
}

/// A horizontal surface plus its pile heightmap.
#[derive(Clone, Debug)]
pub struct Surface {
    pub id: u64,
    pub kind: SurfaceKind,
    pub x0: i32,
    pub x1: i32,
    /// Screen y of the ledge (particles rest on top of it).
    pub y: i32,
    /// Visible portions of the ledge after occlusion.
    pub segments: Vec<(i32, i32)>,
    /// Pile height per column, indexed from `x0`, one value per `COL_W` px.
    pub heights: Vec<f32>,
    /// Last refresh frame that saw this surface (for removal detection).
    seen: u64,
}

impl Surface {
    pub fn column_count(width: i32) -> usize {
        ((width.max(0) as f32) / COL_W).ceil() as usize + 1
    }

    fn mark_seen(&mut self, frame: u64) {
        self.seen = frame;
    }

    fn last_seen_marker(&self) -> u64 {
        self.seen
    }

    pub fn covers(&self, x: f32) -> bool {
        self.segments
            .iter()
            .any(|&(a, b)| x >= a as f32 && x < b as f32)
    }

    /// Interpolated pile height at screen x (0 when outside).
    pub fn height_at(&self, x: f32) -> f32 {
        if self.heights.is_empty() {
            return 0.0;
        }
        let pos = (x - self.x0 as f32) / COL_W;
        let i = pos.floor();
        if i < 0.0 {
            return self.heights[0];
        }
        let i = i as usize;
        if i + 1 >= self.heights.len() {
            return self.heights[self.heights.len() - 1];
        }
        let t = pos - i as f32;
        self.heights[i] * (1.0 - t) + self.heights[i + 1] * t
    }
}

/// A chunk of pile that must fall because its surface moved or vanished.
#[derive(Clone, Copy, Debug)]
pub struct PileRelease {
    pub x: i32,
    pub y: i32,
    pub height: f32,
}

/// Everything that changed during one surface refresh.
#[derive(Default, Debug)]
pub struct SurfaceDelta {
    pub released: Vec<PileRelease>,
    /// Surfaces whose geometry moved (resting particles must be released).
    pub changed_ids: Vec<u64>,
    /// Surfaces that disappeared entirely.
    pub removed_ids: Vec<u64>,
}

impl SurfaceDelta {
    pub fn is_empty(&self) -> bool {
        self.released.is_empty() && self.changed_ids.is_empty() && self.removed_ids.is_empty()
    }
}

/// Tracks all ledges and their piles across frames.
pub struct SurfaceMap {
    pub surfaces: Vec<Surface>,
    frame: u64,
    // Reused scratch buffers so a refresh does not allocate.
    front_rects: Vec<Rect>,
    cutters: Vec<(i32, i32)>,
}

impl SurfaceMap {
    pub fn new() -> Self {
        Self {
            surfaces: Vec::new(),
            frame: 0,
            front_rects: Vec::new(),
            cutters: Vec::new(),
        }
    }

    pub fn surface(&self, id: u64) -> Option<&Surface> {
        self.surfaces.iter().find(|s| s.id == id)
    }

    /// Refresh ledges from the current window list.
    ///
    /// `windows` must be in Z order, front-most first (the order
    /// `EnumWindows` returns). `monitors` is used to skip maximised windows
    /// whose top edge sits on a monitor's top border.
    pub fn update(
        &mut self,
        windows: &[TrackedWindow],
        taskbars: &[Rect],
        monitors: &[Rect],
        bounds: Rect,
        dt: f32,
    ) -> SurfaceDelta {
        let mut delta = SurfaceDelta::default();
        self.frame += 1;
        let frame = self.frame;
        self.front_rects.clear();

        for w in windows {
            if w.ledge_eligible {
                let mut x0 = w.rect.left.max(bounds.left);
                let mut x1 = w.rect.right.min(bounds.right);
                let y = w.rect.top;

                // Skip edges glued to the top of their monitor (maximised /
                // fullscreen windows). Find the monitor at the edge midpoint.
                let mid = (x0 + x1) / 2;
                let at_monitor_top = monitors
                    .iter()
                    .find(|m| mid >= m.left && mid < m.right && y >= m.top && y < m.bottom)
                    .map(|m| y <= m.top + 2)
                    .unwrap_or(y <= bounds.top + 2);

                if x1 - x0 >= 40 && !at_monitor_top {
                    self.cutters.clear();
                    for r in &self.front_rects {
                        if r.top <= y && r.bottom > y {
                            self.cutters.push((r.left, r.right));
                        }
                    }
                    let id = w.id;
                    self.reconcile(id, SurfaceKind::Window, &mut x0, &mut x1, y, &mut delta);
                }
            }
            // Windows behind this one are occluded by it.
            self.front_rects.push(w.rect);
        }

        // Taskbar ledges. Only the top edge of a taskbar docked near the
        // bottom of its own monitor makes sense.
        for (i, tb) in taskbars.iter().enumerate() {
            if tb.height() < 8 || tb.width() < 200 {
                continue;
            }
            let mid_x = tb.left + tb.width() / 2;
            let mid_y = tb.top + tb.height() / 2;
            let Some(mon) = monitors
                .iter()
                .find(|m| mid_x >= m.left && mid_x < m.right && mid_y >= m.top && mid_y < m.bottom)
            else {
                continue;
            };
            if mid_y < mon.top + mon.height() / 2 {
                continue; // top/left/right taskbar: not supported as a ledge
            }
            let mut x0 = tb.left.max(bounds.left);
            let mut x1 = tb.right.min(bounds.right);
            // The taskbar is topmost; nothing reliably occludes its top edge,
            // and stale cutter data from window processing must not leak in.
            self.cutters.clear();
            self.reconcile(
                TASKBAR_ID_BASE + i as u64,
                SurfaceKind::Taskbar,
                &mut x0,
                &mut x1,
                tb.top,
                &mut delta,
            );
        }

        // Anything not seen this frame is gone: release its pile.
        let mut i = 0;
        while i < self.surfaces.len() {
            if self.surfaces[i].last_seen_marker() != frame {
                let s = self.surfaces.swap_remove(i);
                release_all(&s, &mut delta);
                delta.removed_ids.push(s.id);
            } else {
                i += 1;
            }
        }

        // Settle piles: gentle diffusion plus very slow melt.
        for s in &mut self.surfaces {
            let n = s.heights.len();
            for i in 0..n {
                let h = s.heights[i];
                let left = if i > 0 { s.heights[i - 1] } else { h };
                let right = if i + 1 < n { s.heights[i + 1] } else { h };
                let target = (left + right) * 0.5;
                let settle = (2.5 * dt).min(0.5);
                s.heights[i] = (h + (target - h) * settle - 0.02 * dt).max(0.0);
            }
        }

        delta
    }

    fn reconcile(
        &mut self,
        id: u64,
        kind: SurfaceKind,
        x0: &mut i32,
        x1: &mut i32,
        y: i32,
        delta: &mut SurfaceDelta,
    ) {
        let idx = self.surfaces.iter().position(|s| s.id == id);
        if let Some(idx) = idx {
            let s = &mut self.surfaces[idx];
            if s.x0 != *x0 || s.x1 != *x1 || s.y != y {
                release_all(s, delta);
                s.x0 = *x0;
                s.x1 = *x1;
                s.y = y;
                s.heights.clear();
                s.heights.resize(Surface::column_count(s.x1 - s.x0), 0.0);
                delta.changed_ids.push(id);
            }
            s.segments.clear();
            subtract_intervals_into((s.x0, s.x1), &mut self.cutters, &mut s.segments);
            s.mark_seen(self.frame);
        } else {
            let mut segments = Vec::new();
            subtract_intervals_into((*x0, *x1), &mut self.cutters, &mut segments);
            let heights = vec![0.0; Surface::column_count(*x1 - *x0)];
            self.surfaces.push(Surface {
                id,
                kind,
                x0: *x0,
                x1: *x1,
                y,
                segments,
                heights,
                seen: 0,
            });
            if let Some(s) = self.surfaces.last_mut() {
                s.mark_seen(self.frame);
            }
        }
    }

    /// Add pile height at a landing position. Returns true when the column was
    /// already at capacity (the caller may want to slide the particle off).
    pub fn add_height(&mut self, id: u64, x: f32, amount: f32) -> bool {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) else {
            return true;
        };
        if s.heights.is_empty() {
            return true;
        }
        let n = s.heights.len();
        let col = (((x - s.x0 as f32) / COL_W).round() as isize).clamp(0, n as isize - 1) as usize;
        let was_full = s.heights[col] >= PILE_CAP - 0.01;
        s.heights[col] = (s.heights[col] + amount).min(PILE_CAP);
        if col > 0 {
            s.heights[col - 1] = (s.heights[col - 1] + amount * 0.5).min(PILE_CAP);
        }
        if col + 1 < n {
            s.heights[col + 1] = (s.heights[col + 1] + amount * 0.5).min(PILE_CAP);
        }
        was_full
    }

    /// First ledge crossed by a falling particle between `y0` and `y1`.
    /// Returns `(surface_id, ledge_y)`.
    pub fn hit(&self, x: f32, y0: f32, y1: f32) -> Option<(u64, f32)> {
        let mut best: Option<(u64, f32)> = None;
        for s in &self.surfaces {
            let y = s.y as f32;
            if y < y0 || y > y1 {
                continue;
            }
            if !s.covers(x) {
                continue;
            }
            if best.map_or(true, |(_, by)| y < by) {
                best = Some((s.id, y));
            }
        }
        best
    }

    /// Remove every pile (used when switching weather modes).
    pub fn clear_piles(&mut self) {
        for s in &mut self.surfaces {
            s.heights.fill(0.0);
        }
    }
}

impl Default for SurfaceMap {
    fn default() -> Self {
        Self::new()
    }
}

fn release_all(s: &Surface, delta: &mut SurfaceDelta) {
    for (i, &h) in s.heights.iter().enumerate() {
        if h > 0.4 {
            delta.released.push(PileRelease {
                x: s.x0 + (i as f32 * COL_W) as i32,
                y: s.y,
                height: h,
            });
        }
    }
}
