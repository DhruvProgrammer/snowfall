//! Procedurally generated sprites.
//!
//! Every pixel of art in Snowfall is drawn here at startup from maths - no
//! image assets are shipped or copied. Shapes are supersampled 4x4 for smooth
//! edges and stored premultiplied, ready for the canvas blitters.

use super::rgba;
use std::f32::consts::TAU;

/// A small premultiplied-BGRA image.
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Sprite {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![0; w * h],
        }
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, c: u32) {
        self.px[y * self.w + x] = c;
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> u32 {
        self.px[y * self.w + x]
    }

    /// Bilinear sample in pixel coordinates; returns premultiplied colour.
    pub fn sample_bilinear(&self, u: f32, v: f32) -> u32 {
        if u < 0.0 || v < 0.0 || u >= self.w as f32 || v >= self.h as f32 {
            return 0;
        }
        let x0 = u.floor() as usize;
        let y0 = v.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let tx = u - x0 as f32;
        let ty = v - y0 as f32;
        let p00 = self.px[y0 * self.w + x0];
        let p10 = self.px[y0 * self.w + x1];
        let p01 = self.px[y1 * self.w + x0];
        let p11 = self.px[y1 * self.w + x1];
        let mut out = 0u32;
        for shift in [0u32, 8, 16, 24] {
            let ch = |p: u32| ((p >> shift) & 0xFF) as f32;
            let top = ch(p00) + (ch(p10) - ch(p00)) * tx;
            let bottom = ch(p01) + (ch(p11) - ch(p01)) * tx;
            let v = (top + (bottom - top) * ty).clamp(0.0, 255.0) as u32;
            out |= v << shift;
        }
        out
    }
}

/// Supersampled shape rasteriser: `alpha_at` returns coverage 0..1 at a
/// subpixel offset from the sprite centre.
fn rasterize(
    w: usize,
    h: usize,
    color: (u8, u8, u8),
    alpha_at: impl Fn(f32, f32) -> f32,
) -> Sprite {
    const SS: usize = 4;
    let mut sp = Sprite::new(w, h);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = x as f32 + (sx as f32 + 0.5) / SS as f32 - cx;
                    let fy = y as f32 + (sy as f32 + 0.5) / SS as f32 - cy;
                    acc += alpha_at(fx, fy).clamp(0.0, 1.0);
                }
            }
            let a = acc / (SS * SS) as f32;
            if a > 0.004 {
                sp.set(x, y, rgba(color.0, color.1, color.2, (a * 255.0) as u8));
            }
        }
    }
    sp
}

#[inline]
fn smoothstep01(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let apx = px - ax;
    let apy = py - ay;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = apx - abx * t;
    let dy = apy - aby * t;
    (dx * dx + dy * dy).sqrt()
}

fn soft_circle(radius: f32) -> Sprite {
    let d = (radius * 2.0).ceil() as usize + 2;
    rasterize(d, d, (255, 255, 255), |x, y| {
        let dist = (x * x + y * y).sqrt();
        1.0 - smoothstep01(radius * 0.15, radius, dist)
    })
}

fn snow_crystal() -> Sprite {
    let r = 17.0;
    let d = (r * 2.0) as usize + 4;
    let mut sp = rasterize(d, d, (255, 255, 255), move |x, y| {
        let dist = (x * x + y * y).sqrt();
        if dist > r {
            return 0.0;
        }
        let mut best: f32 = 0.0;
        for arm in 0..6 {
            let a = arm as f32 * TAU / 6.0;
            let (dx, dy) = (a.cos(), a.sin());
            let tip = r * 0.95;
            let d0 = seg_dist(x, y, 0.0, 0.0, dx * tip, dy * tip);
            best = best.max(1.0 - smoothstep01(0.0, 1.1, d0));
            // Two pairs of side branches.
            for &(at, len) in &[(tip * 0.5, 5.0f32), (tip * 0.76, 3.5)] {
                let bx = dx * at;
                let by = dy * at;
                for sign in [-1.0f32, 1.0] {
                    let ba = a + sign * 0.72;
                    let ex = bx + ba.cos() * len;
                    let ey = by + ba.sin() * len;
                    let dd = seg_dist(x, y, bx, by, ex, ey);
                    best = best.max(1.0 - smoothstep01(0.0, 0.9, dd));
                }
            }
        }
        // Soft core.
        best = best.max(1.0 - smoothstep01(0.5, 1.8, dist));
        best * (1.0 - smoothstep01(r * 0.8, r, dist))
    });
    // Faint halo behind the arms.
    let halo = soft_circle(6.0);
    for y in 0..sp.h {
        for x in 0..sp.w {
            let hx = x as isize + halo.w as isize / 2 - sp.w as isize / 2;
            let hy = y as isize + halo.h as isize / 2 - sp.h as isize / 2;
            if hx >= 0 && hy >= 0 && (hx as usize) < halo.w && (hy as usize) < halo.h {
                let h = halo.get(hx as usize, hy as usize);
                if h != 0 {
                    let base = sp.get(x, y);
                    sp.set(x, y, super::blend_px(base, super::modulate(h, 0.18)));
                }
            }
        }
    }
    sp
}

/// A simple leaf: pointed lens shape with a centre vein, rotated 40 degrees.
fn leaf(color: (u8, u8, u8)) -> Sprite {
    let size = 34usize;
    let mut sp = rasterize(size, size, color, |x, y| {
        // Rotate into leaf space.
        let a: f32 = -0.7;
        let (s, c) = a.sin_cos();
        let u = x * c - y * s; // along the leaf
        let v = x * s + y * c; // across
        let t = (u / 14.0 + 1.0) * 0.5;
        if !(0.0..=1.0).contains(&t) {
            return 0.0;
        }
        let width = (std::f32::consts::PI * t).sin().powf(0.75) * 5.5;
        1.0 - smoothstep01(width - 1.0, width, v.abs())
    });
    // Darken the vein.
    for y in 0..sp.h {
        for x in 0..sp.w {
            let px = x as f32 - sp.w as f32 * 0.5;
            let py = y as f32 - sp.h as f32 * 0.5;
            let a: f32 = -0.7;
            let (s, c) = a.sin_cos();
            let v = px * s + py * c;
            if v.abs() < 0.7 {
                let base = sp.get(x, y);
                sp.set(x, y, super::modulate(base, 0.72));
            }
        }
    }
    sp
}

/// A five-lobed-ish sakura petal with a notched tip.
fn petal(color: (u8, u8, u8)) -> Sprite {
    let size = 26usize;
    let mut sp = rasterize(size, size, color, |x, y| {
        let u = y / 11.0; // -1..1, tip at +1
        let t = (u + 1.0) * 0.5;
        if !(0.0..=1.0).contains(&t) {
            return 0.0;
        }
        let notch = 1.0 - 0.55 * (-((t - 1.0) * 5.0).exp2());
        let width = (std::f32::consts::PI * t).sin().powf(0.6) * 5.2 * notch;
        let mut a = 1.0 - smoothstep01(width - 0.9, width, x.abs());
        // Carve the tip notch.
        let nd = ((x * x) + ((y - 9.0) * (y - 9.0))).sqrt();
        a *= smoothstep01(1.2, 2.2, nd);
        a
    });
    // Slight centre shading.
    for y in 0..sp.h {
        for x in 0..sp.w {
            let px = x as f32 - sp.w as f32 * 0.5;
            if px.abs() < 0.6 {
                let base = sp.get(x, y);
                sp.set(x, y, super::modulate(base, 0.85));
            }
        }
    }
    sp
}

fn glow(color: (u8, u8, u8)) -> Sprite {
    let r = 11.0;
    let d = 24;
    rasterize(d, d, color, move |x, y| {
        let dist = (x * x + y * y).sqrt();
        if dist > r {
            return 0.0;
        }
        let t = 1.0 - dist / r;
        (t * t * (0.35 + 0.65 * t)).min(1.0)
    })
}

fn ember() -> Sprite {
    let d = 8;
    rasterize(d, d, (255, 230, 190), |x, y| {
        let dist = (x * x + y * y).sqrt();
        (1.0 - dist / 3.2).max(0.0)
    })
}

/// All sprites the renderer needs, generated once at startup.
pub struct Sprites {
    pub snow_soft: [Sprite; 3],
    pub snow_crystal: Sprite,
    pub leaf: Vec<Sprite>,
    pub petal: Vec<Sprite>,
    pub glow: Vec<Sprite>,
    pub ember: Sprite,
}

impl Sprites {
    pub fn new() -> Self {
        let leaf_colors = [
            (198, 60, 44),
            (226, 118, 45),
            (240, 164, 62),
            (142, 88, 46),
            (180, 92, 52),
        ];
        let petal_colors = [(255, 183, 197), (255, 148, 168), (255, 205, 215)];
        let glow_colors = [
            (255, 150, 190),
            (255, 200, 110),
            (150, 210, 255),
            (255, 255, 255),
            (140, 255, 180),
            (190, 150, 255),
        ];
        Self {
            snow_soft: [soft_circle(5.0), soft_circle(9.0), soft_circle(17.0)],
            snow_crystal: snow_crystal(),
            leaf: leaf_colors.iter().map(|&c| leaf(c)).collect(),
            petal: petal_colors.iter().map(|&c| petal(c)).collect(),
            glow: glow_colors.iter().map(|&c| glow(c)).collect(),
            ember: ember(),
        }
    }
}

impl Default for Sprites {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_are_non_empty() {
        let s = Sprites::new();
        assert!(s.snow_soft[0].px.iter().any(|&p| p != 0));
        assert!(s.snow_crystal.px.iter().any(|&p| p != 0));
        assert_eq!(s.leaf.len(), 5);
        assert_eq!(s.petal.len(), 3);
        assert_eq!(s.glow.len(), 6);
    }

    #[test]
    fn bilinear_sample_stays_in_bounds() {
        let s = soft_circle(5.0);
        assert_eq!(s.sample_bilinear(-1.0, 0.0), 0);
        assert_eq!(s.sample_bilinear(0.0, s.h as f32), 0);
        assert_ne!(s.sample_bilinear(s.w as f32 / 2.0, s.h as f32 / 2.0), 0);
    }
}
