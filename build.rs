//! Build script: embeds the application icon.
//!
//! The icon is generated procedurally - no binary assets live in the repo - and
//! compiled with `windres` (MinGW) or `rc.exe` (Windows SDK) when available.
//! Without either tool the app still builds and runs, it just keeps the default
//! exe icon. DPI awareness does not depend on resources: the app calls
//! `SetProcessDpiAwarenessContext(PerMonitorV2)` before creating any window.

use std::path::{Path, PathBuf};
use std::process::Command;

const APP_NAME: &str = "Snowfall";
const VERSION: &str = "0.2.1";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("snowfall.ico");
    if std::fs::write(&ico, generate_ico()).is_err() {
        println!("cargo:warning=could not write generated icon");
        return;
    }
    let rc = out.join("snowfall.rc");
    if std::fs::write(&rc, format!("1 ICON \"{icon}\"\n", icon = rc_path(&ico))).is_err() {
        return;
    }

    let Some(compiler) = find_resource_compiler() else {
        println!("cargo:warning=windres/rc.exe not found - building without an exe icon");
        return;
    };

    let res = out.join("snowfall.res");
    let status = if compiler.ends_with("rc.exe") || compiler.ends_with("rc") {
        Command::new(&compiler)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res)
            .arg(&rc)
            .status()
    } else {
        Command::new(&compiler)
            .args(["-O", "coff", "-i"])
            .arg(&rc)
            .arg("-o")
            .arg(&res)
            .status()
    };
    match status {
        Ok(s) if s.success() => {
            // MinGW's windres may only support pe-i386. A resource object is
            // pure data (no relocations), so retargeting the COFF machine
            // field to x86-64 is safe and lets the 64-bit linker accept it.
            if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
                if let Ok(mut bytes) = std::fs::read(&res) {
                    if bytes.len() >= 2 {
                        bytes[0] = 0x64;
                        bytes[1] = 0x86;
                        let _ = std::fs::write(&res, bytes);
                    }
                }
            }
            println!("cargo:rustc-link-arg-bins={}", res.display());
        }
        _ => println!("cargo:warning=resource compilation failed; continuing without an icon"),
    }
    let _ = (APP_NAME, VERSION);
}

fn rc_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

fn find_resource_compiler() -> Option<String> {
    if let Ok(v) = std::env::var("WINDRES") {
        if !v.is_empty() {
            return Some(v);
        }
    }
    for name in ["windres", "windres.exe", "rc.exe"] {
        // Any successful *spawn* means the tool exists; rc.exe does not
        // understand --version, so only the spawn result matters.
        if Command::new(name).arg("--version").output().is_ok() {
            return Some(name.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Procedural icon
// ---------------------------------------------------------------------------

const ICO_SIZES: [usize; 4] = [16, 32, 48, 256];

/// A multi-resolution .ico with a navy rounded square and a white snow crystal.
fn generate_ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = ICO_SIZES.iter().map(|&s| icon_image(s)).collect();

    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (img, &size) in images.iter().zip(ICO_SIZES.iter()) {
        out.push(if size >= 256 { 0 } else { size as u8 });
        out.push(if size >= 256 { 0 } else { size as u8 });
        out.push(0); // palette
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend_from_slice(&img);
    }
    out
}

/// One ICO image: BITMAPINFOHEADER + bottom-up BGRA XOR bitmap + 1bpp AND mask.
fn icon_image(size: usize) -> Vec<u8> {
    let pixels = draw_icon(size);
    let mask_row = size.div_ceil(32) * 4;
    let xor_bytes = size * size * 4;
    let and_bytes = mask_row * size;

    let mut out = Vec::with_capacity(40 + xor_bytes + and_bytes);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // XOR + AND
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((xor_bytes + and_bytes) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // resolution + palette

    // XOR bitmap, bottom-up, straight-alpha BGRA.
    for y in (0..size).rev() {
        for x in 0..size {
            let (r, g, b, a) = pixels[y * size + x];
            out.push(b);
            out.push(g);
            out.push(r);
            out.push(a);
        }
    }
    // AND mask: fully transparent pixels are masked out.
    for y in (0..size).rev() {
        let mut row = vec![0u8; mask_row];
        for x in 0..size {
            if pixels[y * size + x].3 == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

/// Draw the icon at `size`x`size` with 3x3 supersampling. Returns straight-alpha RGBA.
fn draw_icon(size: usize) -> Vec<(u8, u8, u8, u8)> {
    let mut px = vec![(0u8, 0u8, 0u8, 0u8); size * size];
    let scale = size as f32 / 32.0;
    let radius = 7.0 * scale;
    let half = size as f32 / 2.0;
    let bg = (11.0f32, 26.0, 85.0);
    let flake = (248.0f32, 251.0, 255.0);
    let arm_len = 12.0 * scale;
    let thickness = (1.15 * scale).max(0.7);

    const SS: usize = 3;
    for y in 0..size {
        for x in 0..size {
            let mut bg_acc = 0.0;
            let mut flake_acc = 0.0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let fy = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    // Rounded-rectangle background coverage.
                    let qx = (fx - half).abs() - (half - radius - 0.5);
                    let qy = (fy - half).abs() - (half - radius - 0.5);
                    let dx = qx.max(0.0);
                    let dy = qy.max(0.0);
                    let outside = (dx * dx + dy * dy).sqrt() + qx.max(qy).min(0.0) - radius;
                    if outside <= 0.0 {
                        bg_acc += 1.0;
                    }
                    // Crystal: 6 arms with two pairs of branches.
                    let cx = fx - half;
                    let cy = fy - half;
                    let mut d = f32::MAX;
                    for arm in 0..6 {
                        let a = arm as f32 * std::f32::consts::TAU / 6.0;
                        let (ux, uy) = (a.cos(), a.sin());
                        d = d.min(seg_dist(cx, cy, 0.0, 0.0, ux * arm_len, uy * arm_len));
                        for (t, len) in [(0.55f32, 4.2f32), (0.8, 2.6)] {
                            let bx = ux * arm_len * t;
                            let by = uy * arm_len * t;
                            for sign in [-1.0f32, 1.0] {
                                let ba = a + sign * 0.72;
                                d = d.min(seg_dist(
                                    cx,
                                    cy,
                                    bx,
                                    by,
                                    bx + ba.cos() * len * scale,
                                    by + ba.sin() * len * scale,
                                ));
                            }
                        }
                    }
                    if d <= thickness {
                        flake_acc += 1.0;
                    }
                }
            }
            let n = (SS * SS) as f32;
            let bg_a = bg_acc / n;
            let f_a = flake_acc / n;
            if f_a > 0.0 {
                px[y * size + x] = (flake.0 as u8, flake.1 as u8, flake.2 as u8, 255);
            } else if bg_a > 0.0 {
                px[y * size + x] = (bg.0 as u8, bg.1 as u8, bg.2 as u8, (bg_a * 255.0) as u8);
            }
        }
    }
    px
}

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
