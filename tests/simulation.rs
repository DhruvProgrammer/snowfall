//! Integration tests for the headless simulation.
//!
//! Everything here runs without a window, a GPU or Win32: synthetic window
//! rectangles are fed to the world exactly like the platform layer does on a
//! real desktop.

use snowfall::sim::particles::{Kind, Particle};
use snowfall::sim::{Rect, TrackedWindow, WeatherMode, World};

const DT: f32 = 1.0 / 60.0;

fn world(seed: u64) -> World {
    World::new(
        Rect::new(0, 0, 1920, 1080),
        vec![Rect::new(0, 0, 1920, 1080)],
        seed,
    )
}

fn window(id: u64, x0: i32, y: i32, x1: i32) -> TrackedWindow {
    TrackedWindow {
        id,
        rect: Rect::new(x0, y, x1, y + 400),
        ledge_eligible: true,
    }
}

fn run(w: &mut World, windows: &[TrackedWindow], taskbars: &[Rect], seconds: f32) {
    let steps = (seconds / DT) as usize;
    for _ in 0..steps {
        w.update(DT, windows, taskbars);
    }
}

fn count_kind(w: &World, kind: Kind) -> usize {
    w.particles
        .iter_active()
        .filter(|(_, p)| p.kind == kind)
        .count()
}

// ---------------------------------------------------------------------------
// Ledges and piles
// ---------------------------------------------------------------------------

#[test]
fn snow_lands_on_a_window_and_piles_up() {
    let mut w = world(1);
    let windows = [window(42, 100, 200, 900)];
    run(&mut w, &windows, &[], 20.0);

    let surface = w.surfaces.surface(42).expect("window should have a ledge");
    let total: f32 = surface.heights.iter().sum();
    assert!(total > 1.0, "expected a visible pile, got {total}");
    assert!(w.particles.live() > 0, "snow should still be falling");
}

#[test]
fn pile_height_is_capped() {
    let mut w = world(2);
    let windows = [window(7, 0, 400, 400)];
    w.update(DT, &windows, &[]);
    for _ in 0..200 {
        w.surfaces.add_height(7, 200.0, 5.0);
    }
    let s = w.surfaces.surface(7).unwrap();
    assert!(s
        .heights
        .iter()
        .all(|&h| h <= snowfall::sim::surfaces::PILE_CAP + 0.001));
}

#[test]
fn occlusion_removes_hidden_parts_of_a_ledge() {
    let mut w = world(3);
    // Front-most first: the smaller window sits in front of the bigger one and
    // hides the middle of its top edge.
    let windows = [window(1, 100, 500, 400), window(2, 0, 500, 800)];
    w.update(DT, &windows, &[]);
    let back = w.surfaces.surface(2).expect("back window ledge");
    assert_eq!(back.segments, vec![(0, 100), (400, 800)]);
    let front = w.surfaces.surface(1).expect("front window ledge");
    assert_eq!(front.segments, vec![(100, 400)]);
}

#[test]
fn maximised_windows_get_no_ledge() {
    let mut w = world(4);
    // Top edge glued to the monitor top => maximised/fullscreen, no ledge.
    let windows = [window(9, 0, 0, 1920)];
    w.update(DT, &windows, &[]);
    assert!(w.surfaces.surface(9).is_none());
}

#[test]
fn taskbar_is_a_ledge() {
    let mut w = world(5);
    let taskbar = Rect::new(0, 1000, 1920, 1080);
    w.update(DT, &[], &[taskbar]);
    let s = w
        .surfaces
        .surface(snowfall::sim::surfaces::TASKBAR_ID_BASE)
        .expect("taskbar ledge");
    assert_eq!(s.y, 1000);
    assert_eq!(s.segments, vec![(0, 1920)]);
}

#[test]
fn moving_a_window_releases_its_pile() {
    let mut w = world(6);
    let windows = [window(42, 100, 500, 900)];
    w.update(DT, &windows, &[]);
    w.surfaces.add_height(42, 300.0, 10.0);
    let moved = [window(42, 100, 540, 900)];
    w.update(DT, &moved, &[]);
    assert!(
        count_kind(&w, Kind::Clump) > 0,
        "pile should fall as clumps"
    );
}

#[test]
fn closing_a_window_removes_the_surface_and_releases_the_pile() {
    let mut w = world(7);
    let windows = [window(42, 100, 500, 900)];
    w.update(DT, &windows, &[]);
    w.surfaces.add_height(42, 300.0, 8.0);
    w.update(DT, &[], &[]);
    assert!(w.surfaces.surface(42).is_none());
    assert!(count_kind(&w, Kind::Clump) > 0);
}

#[test]
fn resting_particles_fall_when_their_window_moves() {
    let mut w = world(8);
    let windows = [window(42, 0, 400, 800)];
    w.update(DT, &windows, &[]);
    let idx = w
        .particles
        .spawn(Particle {
            kind: Kind::Leaf,
            x: 200.0,
            y: 399.0,
            resting_on: 42,
            life: 30.0,
            max_life: 30.0,
            alpha: 0.9,
            ..Default::default()
        })
        .expect("spawn");
    let moved = [window(42, 0, 460, 800)];
    w.update(DT, &moved, &[]);
    assert_eq!(w.particles.get(idx).resting_on, 0);
}

// ---------------------------------------------------------------------------
// Effects
// ---------------------------------------------------------------------------

#[test]
fn rain_splashes_when_hitting_a_ledge() {
    let mut w = world(9);
    w.set_mode_immediate(WeatherMode::Rain);
    let windows = [window(1, 0, 300, 1920)];
    let mut saw_splash = false;
    for _ in 0..(8.0 / DT) as usize {
        w.update(DT, &windows, &[]);
        if count_kind(&w, Kind::Splash) + count_kind(&w, Kind::SplashDrop) > 0 {
            saw_splash = true;
            break;
        }
    }
    assert!(saw_splash, "rain should splash on the window ledge");
}

#[test]
fn rain_produces_lightning_eventually() {
    let mut w = world(10);
    w.set_mode_immediate(WeatherMode::Rain);
    let mut saw_flash = false;
    for _ in 0..(70.0 / DT) as usize {
        w.update(DT, &[], &[]);
        if w.flash > 0.5 {
            saw_flash = true;
            break;
        }
    }
    assert!(
        saw_flash,
        "lightning should fire within 70 simulated seconds"
    );
}

#[test]
fn fireworks_launch_and_burst() {
    let mut w = world(11);
    w.set_mode_immediate(WeatherMode::Fireworks);
    let mut saw_shell = false;
    let mut saw_star = false;
    for _ in 0..(8.0 / DT) as usize {
        w.update(DT, &[], &[]);
        saw_shell |= count_kind(&w, Kind::Shell) > 0;
        saw_star |= count_kind(&w, Kind::Star) > 0;
        if saw_shell && saw_star {
            break;
        }
    }
    assert!(saw_shell && saw_star, "shells should burst into stars");
}

#[test]
fn leaves_and_petals_eventually_rest_on_ledges() {
    for mode in [WeatherMode::Leaves, WeatherMode::Sakura] {
        let mut w = world(12);
        w.set_mode_immediate(mode);
        let windows = [window(1, 0, 300, 1920)];
        let mut rested = false;
        for _ in 0..(30.0 / DT) as usize {
            w.update(DT, &windows, &[]);
            rested |= w.particles.iter_active().any(|(_, p)| p.resting_on != 0);
            if rested {
                break;
            }
        }
        assert!(rested, "{mode:?} particles should come to rest");
    }
}

// ---------------------------------------------------------------------------
// Mode switching and scaling
// ---------------------------------------------------------------------------

#[test]
fn mode_switch_cross_fades_instead_of_cutting() {
    let mut w = world(13);
    w.set_mode(WeatherMode::Rain);
    // 0.2 s in: still snow, fading out.
    for _ in 0..12 {
        w.update(DT, &[], &[]);
    }
    assert_eq!(w.mode, WeatherMode::Snow);
    assert!(w.fade < 1.0);
    // After ~1 s the switch is complete and faded back in.
    for _ in 0..60 {
        w.update(DT, &[], &[]);
    }
    assert_eq!(w.mode, WeatherMode::Rain);
    assert!((w.fade - 1.0).abs() < 1e-3);
}

#[test]
fn intensity_scales_particle_count() {
    let mut low = world(14);
    let mut high = world(14);
    low.set_intensity(0.5);
    high.set_intensity(2.0);
    run(&mut low, &[], &[], 3.0);
    run(&mut high, &[], &[], 3.0);
    assert!(
        high.particles.live() > low.particles.live(),
        "high={} low={}",
        high.particles.live(),
        low.particles.live()
    );
}

#[test]
fn simulation_is_deterministic_for_a_seed() {
    let mut a = world(99);
    let mut b = world(99);
    run(&mut a, &[], &[], 2.0);
    run(&mut b, &[], &[], 2.0);
    let pa: Vec<_> = a
        .particles
        .iter_active()
        .map(|(_, p)| (p.kind, p.x, p.y, p.vx, p.vy))
        .collect();
    let pb: Vec<_> = b
        .particles
        .iter_active()
        .map(|(_, p)| (p.kind, p.x, p.y, p.vx, p.vy))
        .collect();
    assert_eq!(pa, pb);
    assert!(!pa.is_empty());
    // A different seed must diverge.
    let mut c = world(100);
    run(&mut c, &[], &[], 2.0);
    let pc: Vec<_> = c
        .particles
        .iter_active()
        .map(|(_, p)| (p.kind, p.x))
        .collect();
    let pca: Vec<_> = a
        .particles
        .iter_active()
        .map(|(_, p)| (p.kind, p.x))
        .collect();
    assert_ne!(pca, pc);
}

// ---------------------------------------------------------------------------
// Stress / adversarial
// ---------------------------------------------------------------------------

#[test]
fn pool_never_overflows_across_all_modes() {
    let mut w = world(15);
    let windows = [window(1, 0, 200, 960), window(2, 1000, 600, 1900)];
    for mode in WeatherMode::ALL {
        w.set_mode_immediate(mode);
        for _ in 0..(15.0 / DT) as usize {
            w.update(DT, &windows, &[]);
            assert!(
                w.particles.live() <= w.particles.capacity(),
                "pool overflow in {mode:?}"
            );
        }
    }
}

#[test]
fn degenerate_inputs_do_not_panic() {
    let mut w = World::new(Rect::new(0, 0, 1, 1), vec![], 16);
    // Zero/negative dt, tiny bounds, absurd window rects, dt spikes.
    w.update(0.0, &[], &[]);
    w.update(-1.0, &[], &[]);
    let weird = [
        TrackedWindow {
            id: 1,
            rect: Rect::new(-5000, -5000, -4000, -4000),
            ledge_eligible: true,
        },
        TrackedWindow {
            id: 2,
            rect: Rect::new(100, 0, 100, 0),
            ledge_eligible: true,
        },
        TrackedWindow {
            id: 3,
            rect: Rect::new(0, -100, 100000, 100000),
            ledge_eligible: true,
        },
    ];
    w.update(1.0, &weird, &[Rect::new(0, 0, 0, 0)]);
    w.update(DT, &weird, &[]);
}

#[test]
fn simulation_benchmark() {
    // A performance floor against accidental O(n^2) regressions: 20 simulated
    // seconds of 1500+ particles must run in well under a second per frame.
    let mut w = world(17);
    let windows = [window(1, 0, 300, 960), window(2, 1000, 500, 1900)];
    let started = std::time::Instant::now();
    run(&mut w, &windows, &[], 20.0);
    let elapsed = started.elapsed();
    assert!(
        elapsed.as_secs_f32() < 30.0,
        "simulation too slow: {elapsed:?}"
    );
}

#[test]
fn rapid_mode_switching_is_safe() {
    let mut w = world(20);
    let windows = [window(1, 0, 300, 1920)];
    for i in 0..300 {
        w.set_mode(WeatherMode::ALL[i % WeatherMode::ALL.len()]);
        w.update(DT, &windows, &[]);
        assert!(
            (0.0..=1.0).contains(&w.fade),
            "fade out of range: {}",
            w.fade
        );
    }
    // Let the last fade finish.
    for _ in 0..180 {
        w.update(DT, &windows, &[]);
    }
    assert!(w.particles.live() <= w.particles.capacity());
    assert!((w.fade - 1.0).abs() < 1e-3, "fade stuck at {}", w.fade);
}

#[test]
fn switching_modes_clears_old_particles() {
    let mut w = world(30);
    let windows = [window(1, 0, 300, 1920)];
    run(&mut w, &windows, &[], 5.0);
    assert!(count_kind(&w, Kind::Snow) > 0);
    w.set_mode(WeatherMode::Rain);
    run(&mut w, &windows, &[], 1.0);
    assert_eq!(w.mode, WeatherMode::Rain);
    assert_eq!(
        count_kind(&w, Kind::Snow),
        0,
        "old snow must be cleared by the mode switch"
    );
}

#[test]
fn taskbar_segments_are_not_cut_by_stale_window_data() {
    use snowfall::sim::surfaces::TASKBAR_ID_BASE;
    let mut w = world(31);
    let windows = [window(1, 100, 500, 400), window(2, 0, 500, 800)];
    let taskbar = [Rect::new(0, 1000, 1920, 1080)];
    w.update(DT, &windows, &taskbar);
    assert_eq!(
        w.surfaces.surface(TASKBAR_ID_BASE).unwrap().segments,
        vec![(0, 1920)]
    );
    // And it stays whole after the windows close.
    w.update(DT, &[], &taskbar);
    assert_eq!(
        w.surfaces.surface(TASKBAR_ID_BASE).unwrap().segments,
        vec![(0, 1920)]
    );
}

#[test]
fn taskbar_ledge_exists_on_stacked_monitor_layouts() {
    use snowfall::sim::surfaces::TASKBAR_ID_BASE;
    let layouts = [
        vec![Rect::new(0, 0, 1920, 1080), Rect::new(0, 1080, 1920, 2160)],
        vec![Rect::new(0, -1080, 1920, 0), Rect::new(0, 0, 1920, 1080)],
    ];
    for monitors in layouts {
        let bounds = monitors[0].union(monitors[1]);
        let mut w = World::new(bounds, monitors.clone(), 32);
        let m = monitors[0];
        let taskbar = [Rect::new(m.left, m.bottom - 80, m.right, m.bottom)];
        w.update(DT, &[], &taskbar);
        assert!(
            w.surfaces.surface(TASKBAR_ID_BASE).is_some(),
            "taskbar ledge missing for {monitors:?}"
        );
    }
}

#[test]
fn fully_occluded_window_accumulates_nothing() {
    let mut w = world(33);
    let windows = [window(1, 0, 300, 800), window(2, 0, 300, 800)];
    run(&mut w, &windows, &[], 20.0);
    let front: f32 = w.surfaces.surface(1).unwrap().heights.iter().sum();
    let back: f32 = w.surfaces.surface(2).unwrap().heights.iter().sum();
    assert!(front > 1.0, "front pile: {front}");
    assert!(back < 0.01, "fully occluded window accumulated: {back}");
}

#[test]
fn add_height_reports_when_a_column_is_full() {
    use snowfall::sim::surfaces::PILE_CAP;
    let mut w = world(34);
    let windows = [window(1, 0, 400, 400)];
    w.update(DT, &windows, &[]);
    let mut full_at = None;
    for i in 0..60 {
        if w.surfaces.add_height(1, 200.0, 1.0) {
            full_at = Some(i);
            break;
        }
    }
    let idx = full_at.expect("column should fill at the cap");
    assert!(idx >= 15, "filled too early: {idx}");
    let s = w.surfaces.surface(1).unwrap();
    assert!(s.heights.iter().all(|&h| h <= PILE_CAP + 0.001));
}

#[test]
fn monitor_top_and_minimum_width_boundaries() {
    let mut w = world(36);
    w.update(DT, &[window(1, 100, 2, 500)], &[]);
    assert!(w.surfaces.surface(1).is_none(), "top edge at monitor top");
    w.update(DT, &[window(2, 100, 3, 500)], &[]);
    assert!(
        w.surfaces.surface(2).is_some(),
        "3 px below the top is a ledge"
    );
    w.update(DT, &[window(3, 100, 500, 139)], &[]);
    assert!(w.surfaces.surface(3).is_none(), "39 px wide is too narrow");
    w.update(DT, &[window(4, 100, 500, 140)], &[]);
    assert!(w.surfaces.surface(4).is_some(), "40 px wide is accepted");
}

#[test]
fn nan_dt_is_ignored() {
    let mut w = world(35);
    run(&mut w, &[], &[], 1.0);
    let before = w.time;
    w.update(f32::NAN, &[], &[]);
    w.update(f32::INFINITY, &[], &[]);
    assert_eq!(w.time, before);
    assert!(w.time.is_finite());
}

#[test]
fn dt_spikes_are_clamped() {
    let mut w = world(21);
    let before = w.time;
    w.update(10.0, &[], &[]);
    assert!(w.time - before <= 1.0 / 30.0 + 1e-6);
}

#[test]
fn hit_prefers_the_topmost_ledge_below_the_particle() {
    let mut w = world(22);
    let windows = [
        // Short front window: does not vertically cover the back window's edge.
        TrackedWindow {
            id: 1,
            rect: Rect::new(0, 200, 800, 350),
            ledge_eligible: true,
        },
        TrackedWindow {
            id: 2,
            rect: Rect::new(0, 400, 1920, 800),
            ledge_eligible: true,
        },
    ];
    w.update(DT, &windows, &[]);
    // A particle falling from above crosses the y=200 ledge first.
    assert_eq!(w.surfaces.hit(500.0, 0.0, 500.0), Some((1, 200.0)));
    // One already below 200 continues to the y=400 ledge.
    assert_eq!(w.surfaces.hit(500.0, 250.0, 500.0), Some((2, 400.0)));
    // Outside the front window only the back ledge exists.
    assert_eq!(w.surfaces.hit(1500.0, 0.0, 500.0), Some((2, 400.0)));
    assert_eq!(w.surfaces.hit(1500.0, 0.0, 300.0), None);
}
