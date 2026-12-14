// Settings file: %LOCALAPPDATA%\FasTUBE-GPUI-dev\settings.json (dev) / FasTUBE (release).
// Small, self-contained, always readable - missing file = defaults.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark_theme: bool,
    pub accent_name: String,
    pub volume: f32,
    pub muted: bool,
    pub transition_style: String,
    pub transition_seconds: f64,
    pub smart_switch: bool,
    /// User-rebindable keys (gpui keystroke strings): fullscreen, queue column,
    /// global output A/B flip.
    pub bind_fullscreen: String,
    pub bind_queue: String,
    pub bind_ab: String,
    pub quick_pin_a: Option<String>,
    pub quick_pin_b: Option<String>,
    pub window_w: f32,
    pub window_h: f32,
    // Integrations (M10). Discord client id is not a secret; Last.fm keys are app-level
    // keys (the session key goes to the vault, not here).
    pub discord_client_id: String,
    pub discord_enabled: bool,
    pub lastfm_api_key: String,
    pub lastfm_api_secret: String,
    pub lastfm_enabled: bool,
    pub close_to_tray: bool,
    /// Autoplay similar songs (radio) after the queue runs out.
    pub autoplay: bool,
    /// Whether the "Up next" panel was open at last exit.
    pub queue_open: bool,
    /// First page on launch: "Home" / "Explore" / "Library".
    pub start_page: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark_theme: true,
            accent_name: "Purple".into(),
            volume: 1.0,
            muted: false,
            transition_style: "EqualPower".into(),
            transition_seconds: 8.0,
            smart_switch: true,
            bind_fullscreen: "f".into(),
            bind_queue: "q".into(),
            bind_ab: "shift-down".into(),
            quick_pin_a: None,
            quick_pin_b: None,
            window_w: 1180.0,
            window_h: 780.0,
            discord_client_id: String::new(),
            discord_enabled: false,
            lastfm_api_key: String::new(),
            lastfm_api_secret: String::new(),
            lastfm_enabled: false,
            close_to_tray: true,
            autoplay: true,
            queue_open: false,
            start_page: "Home".to_string(),
        }
    }
}

/// Data dir: dev-suffixed unless built in release mode (plan decision, 2026-12-13).
pub fn data_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    if cfg!(debug_assertions) {
        PathBuf::from(base).join("FasTUBE-GPUI-dev")
    } else {
        PathBuf::from(base).join("FasTUBE")
    }
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        match std::fs::read(settings_path()) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        save_json(&settings_path(), self)
    }
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let s = Settings {
            accent_name: "Gold".into(),
            transition_seconds: 4.5,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.accent_name, "Gold");
        assert!((back.transition_seconds - 4.5).abs() < 1e-9);
    }

    #[test]
    fn partial_json_fills_defaults() {
        let back: Settings = serde_json::from_str(r#"{"accent_name":"Red"}"#).unwrap();
        assert_eq!(back.accent_name, "Red");
        assert_eq!(back.volume, 1.0);
        assert!(back.smart_switch);
    }
}
