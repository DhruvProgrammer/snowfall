//! Dev tool: render one realistic frame per weather mode to a PNG so the art
//! can be inspected without running the overlay.
//!
//! Usage: `cargo run --example preview`
//!
//! It draws a fake desktop (gradient, two windows, taskbar), runs the real
//! simulation for a few seconds on top of those window rectangles, composites
//! the transparent overlay over the desktop and writes `preview_<mode>.png`.

use snowfall::render::sprites::Sprites;
use snowfall::render::{render_world, Canvas};
use snowfall::sim::{Rect, TrackedWindow, WeatherMode, World};

const W: usize = 1280;
const H: usize = 720;
const DT: f32 = 1.0 / 60.0;

fn main() {
    let sprites = Sprites::new();
    let windows = [
        TrackedWindow {
            id: 1,
            rect: Rect::new(80, 120, 560, 420),
            ledge_eligible: true,
        },
        TrackedWindow {
            id: 2,
            rect: Rect::new(640, 220, 1180, 560),
            ledge_eligible: true,
        },
    ];
    let taskbar = Rect::new(0, H as i32 - 48, W as i32, H as i32);

    for mode in WeatherMode::ALL {
        let mut world = World::new(
            Rect::new(0, 0, W as i32, H as i32),
            vec![Rect::new(0, 0, W as i32, H as i32)],
            0xC0FFEE,
        );
        world.set_mode_immediate(mode);
        let seconds = match mode {
            WeatherMode::Snow => 14.0,
            WeatherMode::Rain => 6.0,
            WeatherMode::Leaves => 18.0,
            WeatherMode::Sakura => 20.0,
            WeatherMode::Fireworks => 7.0,
        };
        for _ in 0..(seconds / DT) as usize {
            world.update(DT, &windows, &[taskbar]);
        }

        let mut overlay = vec![0u32; W * H];
        {
            let mut canvas = Canvas::new(W, H, &mut overlay);
            render_world(
                &world,
                Rect::new(0, 0, W as i32, H as i32),
                &mut canvas,
                &sprites,
            );
        }

        let mut bg = fake_desktop();
        let desktop_only = bg.clone();
        {
            let mut canvas = Canvas::new(W, H, &mut bg);
            for y in 0..H {
                for x in 0..W {
                    let src = overlay[y * W + x];
                    if src != 0 {
                        canvas.blend(x as i32, y as i32, src);
                    }
                }
            }
        }

        let path = format!("preview_{}.png", mode.slug());
        write_png(&path, W, H, &bg);
        if mode == WeatherMode::Snow {
            write_png("preview_desktop.png", W, H, &desktop_only);
            println!("--- desktop only ---");
            ascii_map(&desktop_only);
            println!("--- snow composite ---");
            ascii_map(&bg);
        }
        println!(
            "wrote {path} (particles={}, ledges={})",
            world.live_particles(),
            world.surfaces.surfaces.len()
        );
    }
}

/// Coarse luminance map for eyeballing layout without an image viewer.
fn ascii_map(buf: &[u32]) {
    let cols = 96;
    let rows = 36;
    for r in 0..rows {
        let mut line = String::with_capacity(cols);
        for c in 0..cols {
            let x = c * W / cols;
            let y = r * H / rows;
            let p = buf[y * W + x];
            let lum = (((p >> 16) & 0xFF) + ((p >> 8) & 0xFF) + (p & 0xFF)) / 3;
            line.push(match lum {
                0..=24 => ' ',
                25..=64 => '.',
                65..=120 => ':',
                121..=180 => '*',
                181..=230 => 'O',
                _ => '#',
            });
        }
        println!("{line}");
    }
}

fn fake_desktop() -> Vec<u32> {
    let mut buf = vec![0u32; W * H];
    {
        let mut c = Canvas::new(W, H, &mut buf);
        // Wallpaper gradient.
        for y in 0..H {
            let t = y as f32 / H as f32;
            let r = (22.0 + 18.0 * t) as u8;
            let g = (28.0 + 22.0 * t) as u8;
            let b = (52.0 + 34.0 * t) as u8;
            c.fill_rect(
                0,
                y as i32,
                W as i32,
                y as i32 + 1,
                snowfall::render::rgba(r, g, b, 255),
            );
        }
        fake_window(&mut c, Rect::new(80, 120, 560, 420), "Files");
        fake_window(&mut c, Rect::new(640, 220, 1180, 560), "Notes");
        // Taskbar.
        c.fill_rect(
            0,
            H as i32 - 48,
            W as i32,
            H as i32,
            snowfall::render::rgba(16, 18, 26, 255),
        );
        c.fill_rect(
            12,
            H as i32 - 36,
            34,
            H as i32 - 14,
            snowfall::render::rgba(90, 120, 200, 255),
        );
        c.fill_rect(
            46,
            H as i32 - 36,
            68,
            H as i32 - 14,
            snowfall::render::rgba(90, 120, 200, 255),
        );
    }
    buf
}

fn fake_window(c: &mut Canvas, r: Rect, title: &str) {
    use snowfall::render::rgba;
    c.fill_rect(r.left, r.top, r.right, r.bottom, rgba(248, 249, 252, 255));
    c.fill_rect(r.left, r.top, r.right, r.top + 34, rgba(232, 235, 243, 255));
    c.fill_rect(
        r.left + 12,
        r.top + 12,
        r.left + 22,
        r.top + 22,
        rgba(240, 100, 100, 255),
    );
    c.fill_rect(
        r.left + 28,
        r.top + 12,
        r.left + 38,
        r.top + 22,
        rgba(240, 200, 100, 255),
    );
    c.fill_rect(
        r.left + 44,
        r.top + 12,
        r.left + 54,
        r.top + 22,
        rgba(110, 210, 130, 255),
    );
    let tw = title.len() as i32 * 8;
    c.fill_rect(
        r.left + (r.width() - tw) / 2,
        r.top + 12,
        r.left + (r.width() + tw) / 2,
        r.top + 22,
        rgba(110, 116, 132, 255),
    );
    for i in 0..7 {
        let y = r.top + 56 + i * 22;
        let w = r.width() - 32 - (i % 3) * 40;
        c.fill_rect(
            r.left + 16,
            y,
            r.left + 16 + w,
            y + 8,
            rgba(222, 226, 235, 255),
        );
    }
}

// ---------------------------------------------------------------------------
// Minimal PNG writer (stored deflate blocks, no dependencies)
// ---------------------------------------------------------------------------

fn write_png(path: &str, w: usize, h: usize, bgra: &[u32]) {
    let mut raw = Vec::with_capacity(h * (1 + w * 4));
    for y in 0..h {
        raw.push(0u8); // filter: none
        for x in 0..w {
            let p = bgra[y * w + x];
            // Opaque background: premultiplied == straight.
            raw.push(((p >> 16) & 0xFF) as u8);
            raw.push(((p >> 8) & 0xFF) as u8);
            raw.push((p & 0xFF) as u8);
            raw.push((p >> 24) as u8);
        }
    }

    let mut zlib = vec![0x78u8, 0x01];
    let mut pos = 0;
    while pos < raw.len() {
        let len = (raw.len() - pos).min(65535);
        let last = pos + len >= raw.len();
        zlib.push(if last { 1 } else { 0 });
        zlib.extend_from_slice(&(len as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(len as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out).expect("write png");
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}
