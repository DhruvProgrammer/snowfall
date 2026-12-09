//! Tiny rotating file logger.
//!
//! Writes to `%LOCALAPPDATA%\Snowfall\logs\snowfall.log`, rotating at 1 MiB
//! and keeping three files. Logging must never take the app down, so every
//! error here is silently ignored.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 1024 * 1024;
const KEEP: usize = 3;

static LOGGER: OnceLock<Mutex<Option<File>>> = OnceLock::new();

pub fn log_dir() -> PathBuf {
    crate::settings::data_dir().join("logs")
}

/// Prepare the log file, rotating old ones if needed.
pub fn init() {
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("snowfall.log");
    if fs::metadata(&path)
        .map(|m| m.len() > MAX_BYTES)
        .unwrap_or(false)
    {
        let _ = fs::remove_file(dir.join(format!("snowfall.{}.log", KEEP - 1)));
        for i in (1..KEEP - 1).rev() {
            let _ = fs::rename(
                dir.join(format!("snowfall.{}.log", i)),
                dir.join(format!("snowfall.{}.log", i + 1)),
            );
        }
        let _ = fs::rename(&path, dir.join("snowfall.0.log"));
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok();
    let _ = LOGGER.set(Mutex::new(file));
    log("INFO", "Snowfall starting");
}

pub fn log(level: &str, msg: &str) {
    let stamp = timestamp();
    let line = format!("[{stamp}] [{level}] {msg}\n");
    if let Some(m) = LOGGER.get() {
        if let Ok(mut guard) = m.lock() {
            if let Some(f) = guard.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }
}

/// `YYYY-MM-DD HH:MM:SS` in UTC, without a date crate.
fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's days → civil date algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_is_1970() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn known_date() {
        // 2024-02-29 (leap day) is 19782 days after the epoch.
        assert_eq!(civil_from_days(19782), (2024, 2, 29));
    }
}
