//! Persisted user settings.
//!
//! Stored as a small JSON object in `%APPDATA%\Snowfall\settings.json`.
//! A hand-written encoder/decoder keeps the dependency list empty and the file
//! human-editable. Unknown keys are ignored, bad values fall back to defaults.

use std::fs;
use std::path::PathBuf;

use crate::sim::WeatherMode;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub mode: WeatherMode,
    pub intensity: f32,
    pub paused: bool,
    pub fps: u32,
    pub pause_on_fullscreen: bool,
    pub pause_on_battery: bool,
    pub wind: f32,
    pub autostart: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: WeatherMode::Snow,
            intensity: 1.0,
            paused: false,
            fps: 60,
            pause_on_fullscreen: true,
            pause_on_battery: true,
            wind: 0.0,
            autostart: false,
        }
    }
}

impl Settings {
    /// Clamp everything into a sane range (also used after loading JSON).
    pub fn sanitize(&mut self) {
        if !self.intensity.is_finite() {
            self.intensity = 1.0;
        }
        if !self.wind.is_finite() {
            self.wind = 0.0;
        }
        self.intensity = self.intensity.clamp(0.1, 2.0);
        self.wind = self.wind.clamp(-150.0, 150.0);
        if self.fps != 30 && self.fps != 60 {
            self.fps = 60;
        }
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\n  \"mode\": \"{}\",\n  \"intensity\": {:.2},\n  \"paused\": {},\n  \"fps\": {},\n  \"pause_on_fullscreen\": {},\n  \"pause_on_battery\": {},\n  \"wind\": {:.1},\n  \"autostart\": {}\n}}\n",
            self.mode.slug(),
            self.intensity,
            self.paused,
            self.fps,
            self.pause_on_fullscreen,
            self.pause_on_battery,
            self.wind,
            self.autostart
        )
    }

    pub fn from_json(src: &str) -> Self {
        let mut s = Settings::default();
        for (key, raw) in parse_object(src) {
            match key.as_str() {
                "mode" => {
                    if let Some(m) = WeatherMode::from_slug(trim_quotes(&raw)) {
                        s.mode = m;
                    }
                }
                "intensity" => {
                    if let Ok(v) = raw.parse::<f32>() {
                        s.intensity = v;
                    }
                }
                "paused" => s.paused = raw == "true",
                "fps" => {
                    if let Ok(v) = raw.parse::<u32>() {
                        s.fps = v;
                    }
                }
                "pause_on_fullscreen" => s.pause_on_fullscreen = raw == "true",
                "pause_on_battery" => s.pause_on_battery = raw == "true",
                "wind" => {
                    if let Ok(v) = raw.parse::<f32>() {
                        s.wind = v;
                    }
                }
                "autostart" => s.autostart = raw == "true",
                _ => {}
            }
        }
        s.sanitize();
        s
    }
}

/// `%APPDATA%\Snowfall`
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("Snowfall")
}

/// `%LOCALAPPDATA%\Snowfall`
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(config_dir);
    base.join("Snowfall")
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

/// Load settings, falling back to defaults when the file is missing or broken.
pub fn load() -> Settings {
    match fs::read_to_string(settings_path()) {
        Ok(src) => Settings::from_json(&src),
        Err(_) => Settings::default(),
    }
}

pub fn save(settings: &Settings) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    // Write-then-rename so a crash can never leave a truncated settings file.
    let tmp = dir.join("settings.json.tmp");
    fs::write(&tmp, settings.to_json())?;
    fs::rename(tmp, dir.join("settings.json"))
}

fn trim_quotes(s: &str) -> &str {
    s.trim().trim_matches('"')
}

/// Extremely small JSON object scanner: returns `(key, raw value)` pairs for
/// the flat object we write ourselves. Not a general JSON parser, but tolerant
/// of whitespace, order and unknown keys.
fn parse_object(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Find the next quoted key.
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let (key, next) = match read_string(bytes, i) {
            Some(v) => v,
            None => break,
        };
        i = next;
        // Skip whitespace and the colon.
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            continue;
        }
        i += 1;
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        let value = if i < bytes.len() && bytes[i] == b'"' {
            match read_string(bytes, i) {
                Some((v, next)) => {
                    i = next;
                    format!("\"{}\"", v)
                }
                None => break,
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b',' && bytes[i] != b'}' {
                i += 1;
            }
            String::from_utf8_lossy(&bytes[start..i]).trim().to_string()
        };
        out.push((key, value));
    }
    out
}

fn read_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    let mut i = start + 1;
    let mut s = String::new();
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((s, i + 1)),
            b'\\' if i + 1 < bytes.len() => {
                i += 1;
                match bytes[i] {
                    b'n' => s.push('\n'),
                    b't' => s.push('\t'),
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    other => s.push(other as char),
                }
            }
            b => s.push(b as char),
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let s = Settings {
            mode: WeatherMode::Fireworks,
            intensity: 1.5,
            paused: true,
            fps: 30,
            autostart: true,
            wind: -42.0,
            ..Settings::default()
        };
        let parsed = Settings::from_json(&s.to_json());
        assert_eq!(parsed, s);
    }

    #[test]
    fn unknown_keys_and_garbage_are_ignored() {
        let s = Settings::from_json(
            r#"{ "mode": "sakura", "mystery": [1,2,3], "intensity": "nope", "fps": 999 }"#,
        );
        assert_eq!(s.mode, WeatherMode::Sakura);
        assert_eq!(s.intensity, 1.0);
        assert_eq!(s.fps, 60);
    }

    #[test]
    fn empty_input_gives_defaults() {
        assert_eq!(Settings::from_json(""), Settings::default());
    }

    #[test]
    fn clamping() {
        let mut s = Settings::from_json(r#"{"intensity": 99, "wind": -9999}"#);
        assert_eq!(s.intensity, 2.0);
        assert_eq!(s.wind, -150.0);
        s.fps = 12;
        s.sanitize();
        assert_eq!(s.fps, 60);
    }
}
