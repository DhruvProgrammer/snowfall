//! The five weather effects.
//!
//! Each effect is a small state machine that spawns and integrates its own
//! particles through [`Ctx`]. All of it is pure logic: no Win32, no I/O, so
//! the whole module is unit-testable headlessly.

use std::f32::consts::TAU;

use super::geom::Rect;
use super::particles::{Kind, Particle, ParticlePool};
use super::rng::Rng;
use super::surfaces::SurfaceMap;
use super::{Pointer, WeatherMode};

/// Everything an effect is allowed to touch during one tick.
pub struct Ctx<'a> {
    pub particles: &'a mut ParticlePool,
    pub surfaces: &'a mut SurfaceMap,
    pub rng: &'a mut Rng,
    pub pointer: Pointer,
    pub bounds: Rect,
    pub monitors: &'a [Rect],
    pub intensity: f32,
    pub wind: f32,
    pub time: f32,
    /// 1.0 normally, dips to 0 during a mode cross-fade.
    pub fade: f32,
    /// Lightning flash level, written by the rain effect.
    pub flash: &'a mut f32,
}

impl Ctx<'_> {
    /// A spawn point just above a random monitor, weighted by width.
    pub fn top_spawn(&mut self) -> (f32, f32) {
        let total: i64 = self.monitors.iter().map(|m| m.width() as i64).sum();
        if total <= 0 {
            return (
                self.rng
                    .range(self.bounds.left as f32, self.bounds.right as f32),
                self.bounds.top as f32 - 8.0,
            );
        }
        let mut pick = self.rng.range(0.0, total as f32);
        for m in self.monitors {
            let w = m.width() as f32;
            if pick < w {
                return (m.left as f32 + pick, m.top as f32 - 10.0);
            }
            pick -= w;
        }
        (self.bounds.left as f32, self.bounds.top as f32 - 10.0)
    }

    /// A launch point near the bottom of a random monitor.
    pub fn bottom_spawn(&mut self) -> (f32, f32) {
        if self.monitors.is_empty() {
            return (
                self.rng
                    .range(self.bounds.left as f32, self.bounds.right as f32),
                self.bounds.bottom as f32,
            );
        }
        let idx = self.rng.int(0, self.monitors.len() as i32) as usize;
        let m = self.monitors[idx];
        let x0 = m.left as f32 + 40.0;
        let x1 = m.right as f32 - 40.0;
        let x = if x1 > x0 {
            self.rng.range(x0, x1)
        } else {
            (m.left + m.right) as f32 * 0.5
        };
        (
            x,
            m.bottom as f32 - self.rng.range(10.0, m.height().max(20) as f32 * 0.3),
        )
    }

    fn width_scale(&self) -> f32 {
        let total: i64 = self.monitors.iter().map(|m| m.width() as i64).sum();
        (total as f32 / 1920.0).clamp(0.5, 3.0)
    }
}

// ---------------------------------------------------------------------------
// Snow
// ---------------------------------------------------------------------------

pub struct SnowState {
    spawn_acc: f32,
    dead: Vec<u32>,
}

impl SnowState {
    fn new() -> Self {
        Self {
            spawn_acc: 0.0,
            dead: Vec::new(),
        }
    }
}

fn update_snow(s: &mut SnowState, ctx: &mut Ctx, dt: f32) {
    if ctx.fade > 0.01 {
        let rate = 105.0 * ctx.intensity * ctx.width_scale() * ctx.fade;
        s.spawn_acc += rate * dt;
        while s.spawn_acc >= 1.0 {
            s.spawn_acc -= 1.0;
            let (x, y) = ctx.top_spawn();
            let size = ctx.rng.range(1.6, 4.8);
            let depth = ((size - 1.6) / 3.2).clamp(0.0, 1.0);
            let p = Particle {
                kind: Kind::Snow,
                x,
                y,
                vx: ctx.rng.range(-8.0, 8.0),
                vy: 26.0 + depth * 58.0,
                size,
                phase: ctx.rng.range(0.0, TAU),
                spin: ctx.rng.range(-0.6, 0.6),
                alpha: 0.35 + depth * 0.55,
                color: if size > 3.8 && ctx.rng.chance(0.4) {
                    1
                } else {
                    0
                },
                life: 90.0,
                max_life: 90.0,
                ..Default::default()
            };
            ctx.particles.spawn(p);
        }
    }

    let particles = &mut *ctx.particles;
    let surfaces = &mut *ctx.surfaces;
    let wind = ctx.wind;
    let time = ctx.time;
    let bounds = ctx.bounds;
    let cap = particles.capacity() as u32;

    for i in 0..cap {
        let p = particles.get_mut(i);
        if !p.active || p.kind != Kind::Snow {
            continue;
        }
        let old_y = p.y;
        let sway = (time * 1.4 + p.phase).sin() * (10.0 + p.size * 3.0);
        p.x += (sway + wind + p.vx) * dt;
        p.y += p.vy * dt;
        p.rot += p.spin * dt;
        if p.y > bounds.bottom as f32 + 30.0 {
            s.dead.push(i);
            continue;
        }
        if p.x < bounds.left as f32 - 20.0 {
            p.x = bounds.right as f32 + 10.0;
        } else if p.x > bounds.right as f32 + 20.0 {
            p.x = bounds.left as f32 - 10.0;
        }
        if let Some((id, ledge_y)) = surfaces.hit(p.x, old_y, p.y) {
            let full = surfaces.add_height(id, p.x, 0.35 + p.size * 0.12);
            if full {
                // Pile is capped here: slide off and keep falling.
                p.y = ledge_y + 1.0;
                p.vx = if p.vx >= 0.0 { 30.0 } else { -30.0 };
                p.vy *= 0.6;
            } else {
                s.dead.push(i);
            }
        }
    }
    for i in s.dead.drain(..) {
        particles.kill(i);
    }
}

// ---------------------------------------------------------------------------
// Rain
// ---------------------------------------------------------------------------

pub struct RainState {
    spawn_acc: f32,
    next_flash: f32,
    dead: Vec<u32>,
    /// (x, y, strength) splash requests collected during the loop.
    splashes: Vec<(f32, f32, f32)>,
}

impl RainState {
    fn new() -> Self {
        Self {
            spawn_acc: 0.0,
            next_flash: 18.0,
            dead: Vec::new(),
            splashes: Vec::new(),
        }
    }
}

fn update_rain(s: &mut RainState, ctx: &mut Ctx, dt: f32) {
    // Lightning scheduling runs even while fading, but only while rain is up.
    s.next_flash -= dt;
    if s.next_flash <= 0.0 {
        *ctx.flash = 1.0;
        s.next_flash = ctx.rng.range(20.0, 60.0);
    }

    if ctx.fade > 0.01 {
        let rate = 170.0 * ctx.intensity * ctx.width_scale() * ctx.fade;
        s.spawn_acc += rate * dt;
        while s.spawn_acc >= 1.0 {
            s.spawn_acc -= 1.0;
            let (x, y) = ctx.top_spawn();
            let vy = ctx.rng.range(650.0, 1150.0);
            let p = Particle {
                kind: Kind::Rain,
                x,
                y,
                vx: ctx.wind * 2.0 + ctx.rng.range(-25.0, 25.0),
                vy,
                size: ctx.rng.range(8.0, 20.0),
                alpha: ctx.rng.range(0.25, 0.5),
                color: if ctx.rng.chance(0.15) { 1 } else { 0 },
                life: 5.0,
                max_life: 5.0,
                ..Default::default()
            };
            ctx.particles.spawn(p);
        }
    }

    let particles = &mut *ctx.particles;
    let surfaces = &*ctx.surfaces;
    let bounds = ctx.bounds;
    let cap = particles.capacity() as u32;

    for i in 0..cap {
        let p = particles.get_mut(i);
        if !p.active {
            continue;
        }
        match p.kind {
            Kind::Rain => {
                let old_y = p.y;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                let hit = surfaces.hit(p.x, old_y, p.y);
                if let Some((_, ledge_y)) = hit {
                    s.splashes.push((p.x, ledge_y, p.vy / 900.0));
                    s.dead.push(i);
                } else if p.y > bounds.bottom as f32 + 10.0 {
                    s.dead.push(i);
                }
            }
            Kind::Splash => {
                p.life -= dt;
                if p.life <= 0.0 {
                    s.dead.push(i);
                }
            }
            Kind::SplashDrop => {
                p.vy += 520.0 * dt;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                p.life -= dt;
                if p.life <= 0.0 || p.y > bounds.bottom as f32 + 10.0 {
                    s.dead.push(i);
                }
            }
            _ => {}
        }
    }
    for i in s.dead.drain(..) {
        particles.kill(i);
    }

    // Splash particles are spawned after the loop so the pool is not borrowed.
    for (x, y, strength) in s.splashes.drain(..) {
        let n = 3 + (strength * 3.0) as i32;
        for _ in 0..n {
            let p = Particle {
                kind: Kind::SplashDrop,
                x: x + ctx.rng.range(-6.0, 6.0),
                y,
                vx: ctx.rng.range(-90.0, 90.0),
                vy: ctx.rng.range(-40.0, -170.0),
                size: ctx.rng.range(0.8, 2.0),
                alpha: 0.55,
                life: ctx.rng.range(0.15, 0.4),
                max_life: 0.4,
                ..Default::default()
            };
            ctx.particles.spawn(p);
        }
        let ring = Particle {
            kind: Kind::Splash,
            x,
            y: y - 1.0,
            size: 3.0 + strength * 4.0,
            alpha: 0.5,
            life: 0.35,
            max_life: 0.35,
            color: 0,
            ..Default::default()
        };
        ctx.particles.spawn(ring);
    }
}

// ---------------------------------------------------------------------------
// Leaves
// ---------------------------------------------------------------------------

pub struct LeavesState {
    spawn_acc: f32,
    dead: Vec<u32>,
}

impl LeavesState {
    fn new() -> Self {
        Self {
            spawn_acc: 0.0,
            dead: Vec::new(),
        }
    }
}

fn update_leaves(s: &mut LeavesState, ctx: &mut Ctx, dt: f32) {
    if ctx.fade > 0.01 {
        let rate = 11.0 * ctx.intensity * ctx.width_scale() * ctx.fade;
        s.spawn_acc += rate * dt;
        while s.spawn_acc >= 1.0 {
            s.spawn_acc -= 1.0;
            let (x, y) = ctx.top_spawn();
            let p = Particle {
                kind: Kind::Leaf,
                x,
                y,
                vx: ctx.rng.range(-15.0, 15.0),
                vy: ctx.rng.range(35.0, 80.0),
                size: ctx.rng.range(6.0, 13.0),
                rot: ctx.rng.range(0.0, TAU),
                spin: ctx.rng.range(-2.4, 2.4),
                phase: ctx.rng.range(0.0, TAU),
                alpha: 0.9,
                color: ctx.rng.int(0, 5) as u8,
                life: 120.0,
                max_life: 120.0,
                ..Default::default()
            };
            ctx.particles.spawn(p);
        }
    }

    let particles = &mut *ctx.particles;
    let surfaces = &*ctx.surfaces;
    let rng = &mut *ctx.rng;
    let pointer = ctx.pointer;
    let wind = ctx.wind;
    let time = ctx.time;
    let bounds = ctx.bounds;
    let cap = particles.capacity() as u32;

    for i in 0..cap {
        let p = particles.get_mut(i);
        if !p.active || p.kind != Kind::Leaf {
            continue;
        }
        if p.resting_on != 0 {
            p.rest_left -= dt;
            // Fade out gently instead of popping away.
            p.alpha = (p.rest_left / 2.0).clamp(0.0, 0.9);
            // Pointer broom: sweep resting leaves away.
            let dx = p.x - pointer.x;
            let dy = p.y - pointer.y;
            let d2 = dx * dx + dy * dy;
            if d2 < 70.0 * 70.0 && pointer.speed() > 30.0 {
                let d = d2.sqrt().max(1.0);
                p.resting_on = 0;
                p.alpha = 0.9;
                p.vx = dx / d * (90.0 + pointer.speed() * 0.8) + rng.range(-30.0, 30.0);
                p.vy = rng.range(-120.0, -30.0);
                p.spin = rng.range(-4.0, 4.0);
            } else if p.rest_left <= 0.0 {
                s.dead.push(i);
            }
            continue;
        }
        let old_y = p.y;
        p.x += (p.vx + (time * 1.8 + p.phase).sin() * 45.0 + wind) * dt;
        p.y += p.vy * dt;
        p.rot += p.spin * dt;
        if p.y > bounds.bottom as f32 + 20.0 {
            s.dead.push(i);
            continue;
        }
        if let Some((id, ledge_y)) = surfaces.hit(p.x, old_y, p.y) {
            p.resting_on = id;
            p.y = ledge_y - 1.5;
            p.vx = 0.0;
            p.vy = 0.0;
            p.spin = 0.0;
            p.rot = rng.range(-0.3, 0.3);
            p.rest_left = rng.range(8.0, 25.0);
        }
    }
    for i in s.dead.drain(..) {
        particles.kill(i);
    }
}

// ---------------------------------------------------------------------------
// Sakura
// ---------------------------------------------------------------------------

pub struct SakuraState {
    spawn_acc: f32,
    dead: Vec<u32>,
}

impl SakuraState {
    fn new() -> Self {
        Self {
            spawn_acc: 0.0,
            dead: Vec::new(),
        }
    }
}

fn update_sakura(s: &mut SakuraState, ctx: &mut Ctx, dt: f32) {
    if ctx.fade > 0.01 {
        let rate = 8.0 * ctx.intensity * ctx.width_scale() * ctx.fade;
        s.spawn_acc += rate * dt;
        while s.spawn_acc >= 1.0 {
            s.spawn_acc -= 1.0;
            let (x, y) = ctx.top_spawn();
            let p = Particle {
                kind: Kind::Petal,
                x,
                y,
                vx: ctx.rng.range(-10.0, 10.0),
                vy: ctx.rng.range(18.0, 34.0),
                size: ctx.rng.range(5.0, 10.0),
                rot: ctx.rng.range(0.0, TAU),
                spin: ctx.rng.range(-1.2, 1.2),
                phase: ctx.rng.range(0.0, TAU),
                alpha: 0.85,
                color: ctx.rng.int(0, 2) as u8,
                life: 180.0,
                max_life: 180.0,
                ..Default::default()
            };
            ctx.particles.spawn(p);
        }
    }

    let particles = &mut *ctx.particles;
    let surfaces = &*ctx.surfaces;
    let rng = &mut *ctx.rng;
    let wind = ctx.wind;
    let time = ctx.time;
    let bounds = ctx.bounds;
    let cap = particles.capacity() as u32;

    for i in 0..cap {
        let p = particles.get_mut(i);
        if !p.active || p.kind != Kind::Petal {
            continue;
        }
        if p.resting_on != 0 {
            p.rest_left -= dt;
            p.alpha = (p.rest_left / 5.0).clamp(0.0, 0.85);
            if p.rest_left <= 0.0 {
                s.dead.push(i);
            }
            continue;
        }
        let old_y = p.y;
        p.x += (p.vx + (time * 0.8 + p.phase).sin() * 32.0 + wind * 0.6) * dt;
        p.y += p.vy * dt;
        p.rot += p.spin * dt;
        if p.y > bounds.bottom as f32 + 20.0 {
            s.dead.push(i);
            continue;
        }
        if let Some((id, ledge_y)) = surfaces.hit(p.x, old_y, p.y) {
            p.resting_on = id;
            p.y = ledge_y - 1.5;
            p.vx = 0.0;
            p.vy = 0.0;
            p.spin = 0.0;
            p.rot = rng.range(-0.4, 0.4);
            p.rest_left = rng.range(30.0, 90.0);
        }
    }
    for i in s.dead.drain(..) {
        particles.kill(i);
    }
}

// ---------------------------------------------------------------------------
// Fireworks
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Burst {
    x: f32,
    y: f32,
    color: u8,
    pattern: u8,
}

#[derive(Clone, Copy)]
struct TrailDot {
    x: f32,
    y: f32,
    vy: f32,
    color: u8,
}

pub struct FireworksState {
    next_launch: f32,
    dead: Vec<u32>,
    bursts: Vec<Burst>,
    trail: Vec<TrailDot>,
}

impl FireworksState {
    fn new() -> Self {
        Self {
            next_launch: 0.4,
            dead: Vec::new(),
            bursts: Vec::new(),
            trail: Vec::new(),
        }
    }
}

fn update_fireworks(s: &mut FireworksState, ctx: &mut Ctx, dt: f32) {
    s.next_launch -= dt;
    if s.next_launch <= 0.0 && ctx.fade > 0.5 {
        s.next_launch = ctx.rng.range(0.9, 2.8) / ctx.intensity.max(0.2);
        let (x, y) = ctx.bottom_spawn();
        let p = Particle {
            kind: Kind::Shell,
            x,
            y,
            vx: ctx.rng.range(-25.0, 25.0),
            vy: -ctx.rng.range(520.0, 760.0),
            size: 2.2,
            alpha: 1.0,
            color: ctx.rng.int(0, 6) as u8,
            life: ctx.rng.range(1.0, 1.7),
            max_life: 1.7,
            aux: 0.0,
            ..Default::default()
        };
        ctx.particles.spawn(p);
    }

    let particles = &mut *ctx.particles;
    let rng = &mut *ctx.rng;
    let bounds = ctx.bounds;
    let cap = particles.capacity() as u32;

    for i in 0..cap {
        let p = particles.get_mut(i);
        if !p.active {
            continue;
        }
        match p.kind {
            Kind::Shell => {
                p.vy += 200.0 * dt;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                p.life -= dt;
                p.aux -= dt;
                if p.aux <= 0.0 {
                    p.aux = 0.035;
                    s.trail.push(TrailDot {
                        x: p.x,
                        y: p.y + 2.0,
                        vy: rng.range(10.0, 40.0),
                        color: p.color,
                    });
                }
                if p.vy >= -70.0 || p.life <= 0.0 {
                    s.bursts.push(Burst {
                        x: p.x,
                        y: p.y,
                        color: p.color,
                        pattern: (rng.next_u32() % 3) as u8,
                    });
                    s.dead.push(i);
                }
            }
            Kind::Star => {
                let gravity = if p.color == 5 { 260.0 } else { 170.0 };
                p.vy += gravity * dt;
                p.vx *= 1.0 - 0.55 * dt;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                p.life -= dt;
                let t = (p.life / p.max_life).clamp(0.0, 1.0);
                p.alpha = t.powf(0.7);
                if p.life <= 0.0 || p.y > bounds.bottom as f32 + 20.0 {
                    s.dead.push(i);
                }
            }
            Kind::Ember => {
                p.vy += 120.0 * dt;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                p.life -= dt;
                p.alpha = (p.life / p.max_life).clamp(0.0, 1.0) * 0.8;
                if p.life <= 0.0 {
                    s.dead.push(i);
                }
            }
            _ => {}
        }
    }
    for i in s.dead.drain(..) {
        particles.kill(i);
    }

    // Shell trails.
    for t in s.trail.drain(..) {
        let p = Particle {
            kind: Kind::Ember,
            x: t.x,
            y: t.y,
            vx: 0.0,
            vy: t.vy,
            size: 1.6,
            alpha: 0.8,
            color: t.color,
            life: 0.5,
            max_life: 0.5,
            ..Default::default()
        };
        ctx.particles.spawn(p);
    }

    // Bursts: spawn stars after the loop so the pool is not borrowed.
    for b in s.bursts.drain(..) {
        let count = rng.int(60, 121) as usize;
        let max_speed = if b.pattern == 0 { 320.0 } else { 260.0 };
        for k in 0..count {
            let angle = match b.pattern {
                1 => (k as f32 / count as f32) * TAU + rng.range(-0.03, 0.03),
                _ => rng.range(0.0, TAU),
            };
            let speed = match b.pattern {
                0 => max_speed * rng.f32().sqrt(),
                1 => max_speed * rng.range(0.85, 1.05),
                _ => rng.range(60.0, 150.0),
            };
            let life = rng.range(1.2, 2.4);
            let p = Particle {
                kind: Kind::Star,
                x: b.x,
                y: b.y,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed,
                size: rng.range(1.6, 3.4),
                alpha: 1.0,
                color: if rng.chance(0.18) { 3 } else { b.color },
                life,
                max_life: life,
                ..Default::default()
            };
            ctx.particles.spawn(p);
        }
    }
}

// ---------------------------------------------------------------------------
// Dispatcher
// ---------------------------------------------------------------------------

pub enum EffectState {
    Snow(SnowState),
    Rain(RainState),
    Leaves(LeavesState),
    Sakura(SakuraState),
    Fireworks(FireworksState),
}

impl EffectState {
    pub fn for_mode(mode: WeatherMode) -> Self {
        match mode {
            WeatherMode::Snow => Self::Snow(SnowState::new()),
            WeatherMode::Rain => Self::Rain(RainState::new()),
            WeatherMode::Leaves => Self::Leaves(LeavesState::new()),
            WeatherMode::Sakura => Self::Sakura(SakuraState::new()),
            WeatherMode::Fireworks => Self::Fireworks(FireworksState::new()),
        }
    }

    pub fn update(&mut self, ctx: &mut Ctx, dt: f32) {
        match self {
            Self::Snow(s) => update_snow(s, ctx, dt),
            Self::Rain(s) => update_rain(s, ctx, dt),
            Self::Leaves(s) => update_leaves(s, ctx, dt),
            Self::Sakura(s) => update_sakura(s, ctx, dt),
            Self::Fireworks(s) => update_fireworks(s, ctx, dt),
        }
    }
}
