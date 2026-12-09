//! Fixed-capacity, allocation-free particle pool.
//!
//! Slots are preallocated once; spawning and killing only moves indices
//! between a free list and the live set, so the per-frame path never
//! allocates.

/// What a particle represents. The renderer draws each kind differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Snow,
    Rain,
    Splash,
    SplashDrop,
    Leaf,
    Petal,
    Shell,
    Star,
    Ember,
    Clump,
}

/// One particle. Kept plain-old-data so the whole pool is a flat `Vec`.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub active: bool,
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// Radius / length in pixels, meaning depends on `kind`.
    pub size: f32,
    pub rot: f32,
    pub spin: f32,
    pub life: f32,
    pub max_life: f32,
    /// Per-particle random phase for sway / flutter.
    pub phase: f32,
    /// Palette index; the renderer maps it to a colour.
    pub color: u8,
    pub alpha: f32,
    /// Surface id a leaf/petal is resting on (0 = airborne).
    pub resting_on: u64,
    /// Seconds left before a resting particle fades away.
    pub rest_left: f32,
    /// Generic per-kind timer (shell trail cadence, etc).
    pub aux: f32,
}

impl Default for Particle {
    fn default() -> Self {
        Self {
            active: false,
            kind: Kind::Snow,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            size: 0.0,
            rot: 0.0,
            spin: 0.0,
            life: 0.0,
            max_life: 0.0,
            phase: 0.0,
            color: 0,
            alpha: 1.0,
            resting_on: 0,
            rest_left: 0.0,
            aux: 0.0,
        }
    }
}

/// A pool of reusable particle slots.
pub struct ParticlePool {
    slots: Vec<Particle>,
    free: Vec<u32>,
    live: usize,
}

impl ParticlePool {
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: vec![Particle::default(); capacity],
            free: (0..capacity as u32).rev().collect(),
            live: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn live(&self) -> usize {
        self.live
    }

    /// Take a free slot and initialise it. Returns `None` when the pool is full.
    pub fn spawn(&mut self, particle: Particle) -> Option<u32> {
        let idx = self.free.pop()?;
        let slot = &mut self.slots[idx as usize];
        *slot = particle;
        slot.active = true;
        self.live += 1;
        Some(idx)
    }

    /// Return a slot to the free list. Safe to call twice.
    pub fn kill(&mut self, idx: u32) {
        if let Some(p) = self.slots.get_mut(idx as usize) {
            if p.active {
                p.active = false;
                self.live -= 1;
                self.free.push(idx);
            }
        }
    }

    #[inline]
    pub fn get(&self, idx: u32) -> &Particle {
        &self.slots[idx as usize]
    }

    #[inline]
    pub fn get_mut(&mut self, idx: u32) -> &mut Particle {
        &mut self.slots[idx as usize]
    }

    pub fn iter_active(&self) -> impl Iterator<Item = (u32, &Particle)> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, p)| p.active)
            .map(|(i, p)| (i as u32, p))
    }

    pub fn clear(&mut self) {
        for p in &mut self.slots {
            p.active = false;
        }
        self.free.clear();
        self.free.extend((0..self.slots.len() as u32).rev());
        self.live = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(kind: Kind) -> Particle {
        Particle {
            kind,
            ..Default::default()
        }
    }

    #[test]
    fn spawn_and_kill_cycle() {
        let mut pool = ParticlePool::new(4);
        let a = pool.spawn(p(Kind::Snow)).unwrap();
        let b = pool.spawn(p(Kind::Rain)).unwrap();
        assert_eq!(pool.live(), 2);
        pool.kill(a);
        assert_eq!(pool.live(), 1);
        // Double kill must not corrupt the free list.
        pool.kill(a);
        assert_eq!(pool.live(), 1);
        let c = pool.spawn(p(Kind::Leaf)).unwrap();
        assert_eq!(pool.live(), 2);
        assert_ne!(b, c);
    }

    #[test]
    fn respects_capacity() {
        let mut pool = ParticlePool::new(2);
        assert!(pool.spawn(p(Kind::Snow)).is_some());
        assert!(pool.spawn(p(Kind::Snow)).is_some());
        assert!(pool.spawn(p(Kind::Snow)).is_none());
    }

    #[test]
    fn clear_resets_everything() {
        let mut pool = ParticlePool::new(3);
        pool.spawn(p(Kind::Snow));
        pool.clear();
        assert_eq!(pool.live(), 0);
        assert!(pool.spawn(p(Kind::Petal)).is_some());
    }

    #[test]
    fn randomized_spawn_kill_never_corrupts_the_pool() {
        use crate::sim::rng::Rng;
        let mut rng = Rng::new(1234);
        let mut pool = ParticlePool::new(64);
        let mut handles: Vec<u32> = Vec::new();
        for _ in 0..20_000 {
            if rng.chance(0.55) || handles.is_empty() {
                if let Some(h) = pool.spawn(p(Kind::Snow)) {
                    handles.push(h);
                }
            } else {
                let idx = rng.int(0, handles.len() as i32) as usize;
                let h = handles.swap_remove(idx);
                pool.kill(h);
            }
            assert!(pool.live() <= 64);
            assert_eq!(pool.live(), handles.len());
        }
        // The free list must still hold exactly the free slots: after clear we
        // can spawn the full capacity again.
        pool.clear();
        let mut spawned = 0;
        while pool.spawn(p(Kind::Rain)).is_some() {
            spawned += 1;
        }
        assert_eq!(spawned, 64);
    }
}
