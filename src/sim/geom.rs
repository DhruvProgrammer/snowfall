//! Small geometry helpers shared by the simulation and the renderer.

/// A rectangle in physical screen pixels, in the usual Win32 convention
/// (`right`/`bottom` are exclusive).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn is_empty(self) -> bool {
        self.width() == 0 || self.height() == 0
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn intersects(self, other: Rect) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    pub fn union(self, other: Rect) -> Rect {
        Rect::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }
}

/// Subtract a set of intervals from `base`, writing the remaining pieces to `out`.
///
/// Used for occlusion: a window's top edge is only a valid ledge where no
/// window in front of it covers it. `cutters` is sorted in place and may
/// contain unsorted/overlapping/out-of-range intervals.
pub fn subtract_intervals_into(
    base: (i32, i32),
    cutters: &mut [(i32, i32)],
    out: &mut Vec<(i32, i32)>,
) {
    out.clear();
    if base.1 <= base.0 {
        return;
    }
    cutters.sort_unstable();
    let mut cursor = base.0;
    for &(raw_a, raw_b) in cutters.iter() {
        // Ignore degenerate or inverted intervals: a malformed window rect
        // must not produce overlapping output.
        if raw_b <= raw_a {
            continue;
        }
        if raw_b <= cursor || raw_a >= base.1 {
            continue;
        }
        let a = raw_a.max(base.0);
        let b = raw_b.min(base.1);
        if a > cursor {
            out.push((cursor, a));
        }
        if b > cursor {
            cursor = b;
        }
        if cursor >= base.1 {
            return;
        }
    }
    if cursor < base.1 {
        out.push((cursor, base.1));
    }
}

/// Convenience wrapper around [`subtract_intervals_into`].
pub fn subtract_intervals(base: (i32, i32), cutters: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut cutters = cutters.to_vec();
    let mut out = Vec::new();
    subtract_intervals_into(base, &mut cutters, &mut out);
    out
}

/// Linear interpolation.
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth 0..1 ramp between `edge0` and `edge1`.
#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_basics() {
        let r = Rect::new(10, 20, 40, 60);
        assert_eq!(r.width(), 30);
        assert_eq!(r.height(), 40);
        assert!(r.contains(10, 20));
        assert!(!r.contains(40, 20));
        assert!(r.intersects(Rect::new(39, 59, 100, 100)));
        assert!(!r.intersects(Rect::new(40, 20, 50, 50)));
    }

    #[test]
    fn subtract_no_cutters() {
        assert_eq!(subtract_intervals((0, 10), &[]), vec![(0, 10)]);
    }

    #[test]
    fn subtract_partial_and_overlap() {
        assert_eq!(
            subtract_intervals((0, 100), &[(10, 20), (15, 30), (90, 120)]),
            vec![(0, 10), (30, 90)]
        );
    }

    #[test]
    fn subtract_ignores_inverted_intervals() {
        assert_eq!(subtract_intervals((0, 100), &[(20, 10)]), vec![(0, 100)]);
        assert_eq!(
            subtract_intervals((0, 100), &[(30, 10), (40, 60)]),
            vec![(0, 40), (60, 100)]
        );
    }

    #[test]
    fn subtract_full_cover() {
        assert!(subtract_intervals((0, 10), &[(-5, 15)]).is_empty());
    }

    #[test]
    fn subtract_degenerate_base() {
        assert!(subtract_intervals((10, 10), &[]).is_empty());
    }
}
