//! Pure simulation core.
//!
//! Everything in this module is free of Win32 calls, I/O and wall-clock time:
//! the platform layer feeds it window rectangles and cursor positions, and it
//! produces particles and pile heights. That makes the weather fully
//! unit-testable in a headless test runner.

pub mod effects;
pub mod geom;
pub mod particles;
pub mod rng;
pub mod surfaces;

pub use geom::Rect;
pub use surfaces::TrackedWindow;

use effects::{Ctx, EffectState};
use particles::{Kind, Particle, ParticlePool};
use rng::Rng;
use surfaces::SurfaceMap;

/// The five available weather modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherMode {
    Snow,
    Rain,
    Leaves,
    Sakura,
    Fireworks,
}

impl WeatherMode {
    pub const ALL: [WeatherMode; 5] = [
        WeatherMode::Snow,
        WeatherMode::Rain,
        WeatherMode::Leaves,
        WeatherMode::Sakura,
        WeatherMode::Fireworks,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WeatherMode::Snow => "Snow",
            WeatherMode::Rain => "Rain",
            WeatherMode::Leaves => "Leaves",
            WeatherMode::Sakura => "Sakura",
            WeatherMode::Fireworks => "Fireworks",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            WeatherMode::Snow => "snow",
            WeatherMode::Rain => "rain",
            WeatherMode::Leaves => "leaves",
            WeatherMode::Sakura => "sakura",
            WeatherMode::Fireworks => "fireworks",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.slug() == s)
    }
}

/// Cursor position plus per-frame velocity, in screen pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
}

impl Pointer {
    pub fn speed(&self) -> f32 {
        (self.vx * self.vx + self.vy * self.vy).sqrt()
    }
}

/// The whole simulated world: ledges, piles, particles and the active effect.
pub struct World {
    pub bounds: Rect,
    pub monitors: Vec<Rect>,
    pub surfaces: SurfaceMap,
    pub particles: ParticlePool,
    pub rng: Rng,
    pub mode: WeatherMode,
    pub intensity: f32,
    pub wind: f32,
    pub pointer: Pointer,
    pub time: f32,
    /// 1.0 normally; dips through 0 during a mode cross-fade.
    pub fade: f32,
    /// Lightning flash level 0..1 (written by the rain effect).
    pub flash: f32,
    pending_mode: Option<WeatherMode>,
    fade_dir: f32,
    effect: EffectState,
    clump_dead: Vec<u32>,
}

impl World {
    pub fn new(bounds: Rect, monitors: Vec<Rect>, seed: u64) -> Self {
        let monitors = if monitors.is_empty() {
            vec![bounds]
        } else {
            monitors
        };
        Self {
            bounds,
            monitors,
            surfaces: SurfaceMap::new(),
            particles: ParticlePool::new(8192),
            rng: Rng::new(seed),
            mode: WeatherMode::Snow,
            intensity: 1.0,
            wind: 0.0,
            pointer: Pointer::default(),
            time: 0.0,
            fade: 1.0,
            flash: 0.0,
            pending_mode: None,
            fade_dir: 1.0,
            effect: EffectState::for_mode(WeatherMode::Snow),
            clump_dead: Vec::new(),
        }
    }

    pub fn set_monitors(&mut self, bounds: Rect, monitors: Vec<Rect>) {
        self.bounds = bounds;
        if !monitors.is_empty() {
            self.monitors = monitors;
        }
    }

    /// Switch weather mode with a soft fade instead of a hard cut.
    pub fn set_mode(&mut self, mode: WeatherMode) {
        if mode == self.mode {
            // Re-selecting the current mode cancels a pending switch and fades
            // back in; it must not wipe the particles with a hard reset.
            self.pending_mode = None;
            self.fade_dir = 1.0;
            return;
        }
        self.pending_mode = Some(mode);
        self.fade_dir = -1.0;
    }

    /// Switch mode instantly (used at startup, before anything is drawn).
    pub fn set_mode_immediate(&mut self, mode: WeatherMode) {
        self.pending_mode = None;
        self.fade_dir = 1.0;
        self.apply_mode(mode);
        self.fade = 1.0;
    }

    pub fn set_intensity(&mut self, intensity: f32) {
        self.intensity = if intensity.is_finite() {
            intensity.clamp(0.1, 2.0)
        } else {
            1.0
        };
    }

    /// Advance the world. `windows` must be in Z order (front first) and
    /// `taskbars` are the taskbar rectangles in screen coordinates.
    pub fn update(&mut self, dt: f32, windows: &[TrackedWindow], taskbars: &[Rect]) {
        // Spec: never advance more than 1/30 s in one step, so a hitch cannot
        // launch a burst of particles. NaN/Inf must never poison the world.
        if !dt.is_finite() {
            return;
        }
        let dt = dt.clamp(0.0, 1.0 / 30.0);
        if dt == 0.0 {
            return;
        }
        self.time += dt;

        // Cross-fade state machine.
        if let Some(pending) = self.pending_mode {
            if self.fade_dir < 0.0 {
                self.fade = (self.fade - dt / 0.4).max(0.0);
                if self.fade <= 0.0 {
                    self.apply_mode(pending);
                    self.fade_dir = 1.0;
                }
            } else {
                self.fade = (self.fade + dt / 0.4).min(1.0);
                if self.fade >= 1.0 {
                    self.pending_mode = None;
                }
            }
        }

        self.flash = (self.flash - dt * 6.0).max(0.0);

        // Refresh ledges (the caller throttles how often the window list is
        // rebuilt; passing the same list again is cheap).
        let delta = self
            .surfaces
            .update(windows, taskbars, &self.monitors, self.bounds, dt);

        // Pile chunks that slid off become falling clumps.
        for rel in delta.released {
            let p = Particle {
                kind: Kind::Clump,
                x: rel.x as f32 + self.rng.range(-2.0, 2.0),
                y: rel.y as f32 - rel.height * 0.5,
                vx: self.rng.range(-12.0, 12.0),
                vy: self.rng.range(10.0, 40.0),
                size: 2.0 + rel.height * 0.45,
                alpha: 0.9,
                color: 0,
                life: 3.0,
                max_life: 3.0,
                ..Default::default()
            };
            self.particles.spawn(p);
        }

        // Resting leaves/petals on a surface that moved or vanished fall off.
        if !delta.changed_ids.is_empty() || !delta.removed_ids.is_empty() {
            let cap = self.particles.capacity() as u32;
            for i in 0..cap {
                let p = self.particles.get_mut(i);
                if !p.active || p.resting_on == 0 {
                    continue;
                }
                if delta.changed_ids.contains(&p.resting_on)
                    || delta.removed_ids.contains(&p.resting_on)
                {
                    p.resting_on = 0;
                    p.vx = self.rng.range(-40.0, 40.0);
                    p.vy = self.rng.range(-10.0, 40.0);
                    p.spin = self.rng.range(-3.0, 3.0);
                }
            }
        }

        // Active effect.
        {
            let effect = &mut self.effect;
            let mut ctx = Ctx {
                particles: &mut self.particles,
                surfaces: &mut self.surfaces,
                rng: &mut self.rng,
                pointer: self.pointer,
                bounds: self.bounds,
                monitors: &self.monitors,
                intensity: self.intensity,
                wind: self.wind,
                time: self.time,
                fade: self.fade,
                flash: &mut self.flash,
            };
            effect.update(&mut ctx, dt);
        }

        // Clumps released from piles keep falling under gravity.
        let cap = self.particles.capacity() as u32;
        let bottom = self.bounds.bottom as f32 + 20.0;
        for i in 0..cap {
            let p = self.particles.get_mut(i);
            if !p.active || p.kind != Kind::Clump {
                continue;
            }
            p.vy += 350.0 * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.life -= dt;
            if p.life <= 0.0 || p.y > bottom {
                self.clump_dead.push(i);
            }
        }
        for i in self.clump_dead.drain(..) {
            self.particles.kill(i);
        }
    }

    fn apply_mode(&mut self, mode: WeatherMode) {
        self.mode = mode;
        self.effect = EffectState::for_mode(mode);
        self.particles.clear();
        self.surfaces.clear_piles();
        self.flash = 0.0;
        self.fade = 0.0;
    }

    pub fn live_particles(&self) -> usize {
        self.particles.live()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_roundtrip() {
        for m in WeatherMode::ALL {
            assert_eq!(WeatherMode::from_slug(m.slug()), Some(m));
        }
        assert_eq!(WeatherMode::from_slug("hail"), None);
    }

    #[test]
    fn intensity_is_clamped() {
        let mut w = World::new(Rect::new(0, 0, 1920, 1080), vec![], 1);
        w.set_intensity(9.0);
        assert_eq!(w.intensity, 2.0);
        w.set_intensity(-3.0);
        assert_eq!(w.intensity, 0.1);
    }
}
