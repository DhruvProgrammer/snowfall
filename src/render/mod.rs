//! Software renderer for the overlay.
//!
//! Everything is drawn into a premultiplied-BGRA buffer that is handed to
//! `UpdateLayeredWindow`. Drawing is integer math only; no GPU context can be
//! lost and the same code runs on every Windows machine.

pub mod sprites;

use std::f32::consts::TAU;

use crate::sim::particles::{Kind, Particle};
use crate::sim::surfaces::Surface;
use crate::sim::World;
use sprites::Sprites;

/// Pack a premultiplied BGRA colour.
#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let a32 = a as u32;
    let pr = r as u32 * a32 / 255;
    let pg = g as u32 * a32 / 255;
    let pb = b as u32 * a32 / 255;
    (a32 << 24) | (pr << 16) | (pg << 8) | pb
}

/// Divide each of the two packed 16-bit lanes by 255 (rounded), without
/// letting a carry from the low lane bleed into the high one.
#[inline]
fn mul255(x: u32) -> u32 {
    let t = x + 0x0080_0080;
    ((t + ((t >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF
}

/// Source-over blend of two premultiplied colours.
#[inline]
fn blend_px(dst: u32, src: u32) -> u32 {
    // Most pixels are drawn onto an empty canvas: skip all the math.
    if dst == 0 {
        return src;
    }
    let inv = 255 - (src >> 24);
    let rb = mul255((dst & 0x00FF_00FF) * inv) + (src & 0x00FF_00FF);
    let ag = mul255(((dst >> 8) & 0x00FF_00FF) * inv) + ((src >> 8) & 0x00FF_00FF);
    (rb.min(0x00FF_00FF)) | ((ag.min(0x00FF_00FF)) << 8)
}

/// Additive blend (used by fireworks).
#[inline]
fn add_px(dst: u32, src: u32) -> u32 {
    let b = (dst & 0xFF) + (src & 0xFF);
    let g = ((dst >> 8) & 0xFF) + ((src >> 8) & 0xFF);
    let r = ((dst >> 16) & 0xFF) + ((src >> 16) & 0xFF);
    let a = (dst >> 24).max(src >> 24);
    b.min(255) | (g.min(255) << 8) | (r.min(255) << 16) | (a.min(255) << 24)
}

/// Scale a premultiplied colour's alpha (and therefore its intensity).
#[inline]
pub fn modulate(color: u32, factor: f32) -> u32 {
    let m = (factor.clamp(0.0, 1.0) * 255.0) as u32;
    if m == 0 {
        return 0;
    }
    let rb = (((color & 0x00FF_00FF) * m) >> 8) & 0x00FF_00FF;
    let ag = ((((color >> 8) & 0x00FF_00FF) * m) >> 8) & 0x00FF_00FF;
    rb | (ag << 8)
}

/// A view over one monitor's pixel buffer.
pub struct Canvas<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a mut [u32],
}

impl<'a> Canvas<'a> {
    pub fn new(width: usize, height: usize, pixels: &'a mut [u32]) -> Self {
        debug_assert!(pixels.len() >= width * height);
        Self {
            width,
            height,
            pixels,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.pixels[..self.width * self.height].fill(0);
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, src: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || src == 0 {
            return;
        }
        let idx = y as usize * self.width + x as usize;
        self.pixels[idx] = blend_px(self.pixels[idx], src);
    }

    #[inline]
    pub fn add(&mut self, x: i32, y: i32, src: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || src == 0 {
            return;
        }
        let idx = y as usize * self.width + x as usize;
        self.pixels[idx] = add_px(self.pixels[idx], src);
    }

    pub fn fill_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        if color == 0 {
            return;
        }
        let xa = x0.max(0);
        let ya = y0.max(0);
        let xb = x1.min(self.width as i32);
        let yb = y1.min(self.height as i32);
        if xa >= xb || ya >= yb {
            return;
        }
        for y in ya..yb {
            let row = y as usize * self.width;
            for x in xa..xb {
                let idx = row + x as usize;
                self.pixels[idx] = blend_px(self.pixels[idx], color);
            }
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: u32) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs()).max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            self.blend((x0 + dx * t) as i32, (y0 + dy * t) as i32, color);
        }
    }

    /// Nearest-neighbour sprite blit, no rotation. Fast path for snow.
    pub fn blit(&mut self, sp: &sprites::Sprite, cx: f32, cy: f32, scale: f32, alpha: f32) {
        if alpha <= 0.003 || scale <= 0.0 {
            return;
        }
        let w = (sp.w as f32 * scale).max(1.0);
        let h = (sp.h as f32 * scale).max(1.0);
        let x0 = (cx - w * 0.5).round() as i32;
        let y0 = (cy - h * 0.5).round() as i32;
        let dw = w.round() as i32;
        let dh = h.round() as i32;
        for dy in 0..dh {
            let sy = ((dy as f32 / scale) as usize).min(sp.h - 1);
            for dx in 0..dw {
                let sx = ((dx as f32 / scale) as usize).min(sp.w - 1);
                let src = sp.px[sy * sp.w + sx];
                if src != 0 {
                    self.blend(x0 + dx, y0 + dy, modulate(src, alpha));
                }
            }
        }
    }

    /// Bilinear sprite blit with rotation and optional horizontal flip.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rot(
        &mut self,
        sp: &sprites::Sprite,
        cx: f32,
        cy: f32,
        scale: f32,
        alpha: f32,
        rot: f32,
        flip: f32,
        additive: bool,
    ) {
        if alpha <= 0.003 || scale <= 0.001 {
            return;
        }
        let flip = if flip.abs() < 0.12 {
            0.12 * flip.signum()
        } else {
            flip
        };
        let (sin, cos) = rot.sin_cos();
        let hw = sp.w as f32 * 0.5;
        let hh = sp.h as f32 * 0.5;
        // Conservative bounding box of the transformed sprite.
        let ex = (hw * scale * flip.abs() * cos.abs()) + (hh * scale * sin.abs());
        let ey = (hw * scale * flip.abs() * sin.abs()) + (hh * scale * cos.abs());
        let x0 = (cx - ex).floor() as i32;
        let x1 = (cx + ex).ceil() as i32;
        let y0 = (cy - ey).floor() as i32;
        let y1 = (cy + ey).ceil() as i32;
        for dy in y0..=y1 {
            let py = dy as f32 + 0.5 - cy;
            for dx in x0..=x1 {
                let px = dx as f32 + 0.5 - cx;
                // Inverse rotation, then inverse scale/flip into sprite space.
                let lx = px * cos + py * sin;
                let ly = -px * sin + py * cos;
                let u = lx / (scale * flip) + hw;
                let v = ly / scale + hh;
                if u < 0.0 || v < 0.0 || u >= sp.w as f32 || v >= sp.h as f32 {
                    continue;
                }
                let src = sp.sample_bilinear(u, v);
                if src == 0 {
                    continue;
                }
                let src = modulate(src, alpha);
                if additive {
                    self.add(dx, dy, src);
                } else {
                    self.blend(dx, dy, src);
                }
            }
        }
    }

    /// Filled ellipse outline (rain splash ring).
    pub fn ring(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, color: u32) {
        if rx < 0.5 || color == 0 {
            return;
        }
        let steps = (((rx + ry) * 6.0) as i32).max(24);
        for k in 0..steps {
            let t = k as f32 / steps as f32 * TAU;
            self.blend(
                (cx + t.cos() * rx) as i32,
                (cy + t.sin() * ry) as i32,
                color,
            );
        }
    }
}

/// Draw one monitor's slice of the world.
pub fn render_world(
    world: &World,
    monitor: crate::sim::Rect,
    canvas: &mut Canvas,
    sprites: &Sprites,
) {
    let ox = monitor.left;
    let oy = monitor.top;

    // Lightning first, as a background tint, so it neither hides particles nor
    // costs a full-screen blend over already-drawn pixels.
    if world.flash > 0.01 {
        let a = (world.flash * 70.0) as u8;
        canvas.fill_rect(
            0,
            0,
            canvas.width as i32,
            canvas.height as i32,
            rgba(215, 228, 255, a),
        );
    }

    for surface in &world.surfaces.surfaces {
        draw_pile(canvas, surface, ox, oy, world.mode);
    }

    for (_, p) in world.particles.iter_active() {
        // Sprites can straddle a monitor seam, so draw anything whose
        // bounding box may touch this monitor; the canvas clips the rest.
        let margin = 24.0;
        if p.x < monitor.left as f32 - margin
            || p.x >= monitor.right as f32 + margin
            || p.y < monitor.top as f32 - margin
            || p.y >= monitor.bottom as f32 + margin
        {
            continue;
        }
        draw_particle(canvas, p, ox, oy, sprites, world.time, world.fade);
    }
}

fn pile_colors(mode: crate::sim::WeatherMode) -> ((u8, u8, u8), (u8, u8, u8)) {
    use crate::sim::WeatherMode::*;
    match mode {
        Snow => ((255, 255, 255), (200, 216, 238)),
        Leaves => ((242, 176, 92), (140, 78, 40)),
        Sakura => ((255, 214, 224), (228, 146, 172)),
        Rain | Fireworks => ((235, 242, 255), (190, 205, 225)),
    }
}

fn draw_pile(canvas: &mut Canvas, s: &Surface, ox: i32, oy: i32, mode: crate::sim::WeatherMode) {
    if s.heights.is_empty() {
        return;
    }
    let (top_color, bottom_color) = pile_colors(mode);
    for &(seg0, seg1) in &s.segments {
        let xa = seg0.max(ox);
        let xb = seg1.min(ox + canvas.width as i32);
        for x in xa..xb {
            let h = s.height_at(x as f32);
            if h < 0.6 {
                continue;
            }
            let top = s.y as f32 - h;
            let y0 = top.ceil() as i32;
            let y1 = s.y;
            for yy in y0..y1 {
                let t = ((yy as f32 - top) / h).clamp(0.0, 1.0);
                // t = 0 at the top of the pile, 1 at the ledge.
                let r = lerp_u8(top_color.0, bottom_color.0, t);
                let g = lerp_u8(top_color.1, bottom_color.1, t);
                let b = lerp_u8(top_color.2, bottom_color.2, t);
                let a = if t > 0.85 { 210 } else { 240 };
                canvas.blend(x - ox, yy - oy, rgba(r, g, b, a));
            }
        }
    }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).clamp(0.0, 255.0) as u8
}

fn draw_particle(
    canvas: &mut Canvas,
    p: &Particle,
    ox: i32,
    oy: i32,
    sprites: &Sprites,
    time: f32,
    fade: f32,
) {
    let x = p.x - ox as f32;
    let y = p.y - oy as f32;
    let fade = fade.clamp(0.0, 1.0);
    match p.kind {
        Kind::Snow => {
            let a = p.alpha * fade;
            if p.color == 1 {
                canvas.blit_rot(
                    &sprites.snow_crystal,
                    x,
                    y,
                    p.size / 14.0,
                    a,
                    p.rot,
                    1.0,
                    false,
                );
            } else {
                let sp = if p.size < 2.6 {
                    &sprites.snow_soft[0]
                } else if p.size < 3.8 {
                    &sprites.snow_soft[1]
                } else {
                    &sprites.snow_soft[2]
                };
                // Keep the on-screen diameter proportional to the flake's
                // nominal size instead of blowing the soft disc up.
                canvas.blit(sp, x, y, p.size * 2.6 / sp.w as f32, a);
            }
        }
        Kind::Rain => {
            let a = p.alpha * fade;
            canvas.line(
                x,
                y,
                x - p.vx * 0.03,
                y - p.vy * 0.03,
                rgba(185, 214, 255, (a * 190.0) as u8),
            );
        }
        Kind::Splash => {
            let t = (p.life / p.max_life).clamp(0.0, 1.0);
            let r = p.size * (1.0 - t) + 1.0;
            canvas.ring(x, y, r, r * 0.45, rgba(200, 225, 255, (t * 120.0) as u8));
        }
        Kind::SplashDrop => {
            let a = p.alpha * (p.life / p.max_life).clamp(0.0, 1.0);
            canvas.blend(x as i32, y as i32, rgba(205, 228, 255, (a * 200.0) as u8));
        }
        Kind::Leaf => {
            let sp = &sprites.leaf[(p.color as usize) % sprites.leaf.len()];
            let flip = (time * 3.0 + p.phase).cos();
            canvas.blit_rot(sp, x, y, p.size / 12.0, p.alpha * fade, p.rot, flip, false);
        }
        Kind::Petal => {
            let sp = &sprites.petal[(p.color as usize) % sprites.petal.len()];
            let flip = (time * 2.0 + p.phase).cos();
            canvas.blit_rot(sp, x, y, p.size / 10.0, p.alpha * fade, p.rot, flip, false);
        }
        Kind::Shell => {
            let glow = &sprites.glow[(p.color as usize) % sprites.glow.len()];
            canvas.blit_rot(glow, x, y, 0.5, 0.9 * fade, 0.0, 1.0, true);
        }
        Kind::Star => {
            let glow = &sprites.glow[(p.color as usize) % sprites.glow.len()];
            let t = p.alpha.clamp(0.0, 1.0);
            canvas.blit_rot(glow, x, y, 0.35 + p.size * 0.16, t * fade, 0.0, 1.0, true);
        }
        Kind::Ember => {
            canvas.blit(&sprites.ember, x, y, 1.0, p.alpha * fade);
        }
        Kind::Clump => {
            canvas.blit_rot(
                &sprites.snow_soft[2],
                x,
                y,
                p.size / 18.0,
                p.alpha * fade,
                0.0,
                1.0,
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_colour() {
        assert_eq!(rgba(255, 0, 0, 255), 0xFFFF_0000);
        assert_eq!(rgba(255, 0, 0, 0), 0);
        assert_eq!(rgba(0, 0, 255, 255), 0xFF00_00FF);
    }

    #[test]
    fn blending_onto_transparent_keeps_source() {
        let src = rgba(200, 100, 50, 128);
        assert_eq!(blend_px(0, src), src);
    }

    #[test]
    fn opaque_source_replaces_destination() {
        let dst = rgba(10, 20, 30, 255);
        let src = rgba(200, 100, 50, 255);
        assert_eq!(blend_px(dst, src), src);
    }

    #[test]
    fn half_transparent_white_over_white_stays_white() {
        let white = rgba(255, 255, 255, 255);
        let half_white = rgba(255, 255, 255, 128);
        assert_eq!(blend_px(white, half_white), white);
    }

    #[test]
    fn blend_keeps_channels_independent() {
        let red = rgba(255, 0, 0, 255);
        let half_blue = rgba(0, 0, 255, 128);
        let out = blend_px(red, half_blue);
        assert_eq!(out & 0xFF, 128, "blue lane");
        assert_eq!((out >> 8) & 0xFF, 0, "green lane");
        assert_eq!((out >> 16) & 0xFF, 127, "red lane");
        assert_eq!(out >> 24, 255, "alpha lane");
    }

    #[test]
    fn packed_mul255_never_bleeds_between_lanes() {
        // 255*255 in both lanes: each lane must stay 255.
        assert_eq!(mul255(0xFE01_FE01), 0x00FF_00FF);
        // Asymmetric lanes: the low lane must not steal from the high one.
        assert_eq!(mul255(0xFE01_0000), 0x00FF_0000);
        assert_eq!(mul255(0x0000_FE01), 0x0000_00FF);
        // Exhaustive single-lane check against exact division.
        for v in 0..=255u32 {
            for m in 0..=255u32 {
                let exact = (v * m + 127) / 255;
                assert_eq!(mul255(v * m) & 0xFF, exact, "v={v} m={m}");
            }
        }
    }

    #[test]
    fn canvas_clips_blits() {
        let mut buf = vec![0u32; 4 * 4];
        let mut c = Canvas::new(4, 4, &mut buf);
        c.blend(-1, 2, rgba(255, 255, 255, 255));
        c.blend(2, 2, rgba(255, 255, 255, 255));
        assert_eq!(c.pixels[2 * 4 + 2], rgba(255, 255, 255, 255));
    }
}
