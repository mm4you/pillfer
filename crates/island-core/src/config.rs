use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeMode {
    FloatingPill,
    MacBookNotch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialMode {
    LiquidGlass,
    Obsidian,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: String,
    pub remember_shelf: bool,
    pub live_notifications: bool,
    pub notification_allow: Vec<String>,
    pub notification_mute: Vec<String>,
    pub shape_mode: ShapeMode,
    pub material_mode: MaterialMode,
    pub live_backdrop_capture: bool,
    pub glass_refraction_strength: f32,
    pub glass_chromatic_aberration: f32,
    pub glass_bevel_px: f32,
    pub glass_thickness: f32,
    pub hide_in_fullscreen: bool,
    pub cursor_yield: bool,
    pub auto_hide_when_idle: bool,
    pub follow_mouse_monitor: bool,
    pub preferred_monitor: String,
    pub pin_hotkey: bool,
    pub mic_hotkey: bool,
    pub notes_hotkey: bool,
    pub hook_port: u16,
    pub vinyl_artwork: bool,
    pub magnetic_reach: bool,
    pub run_at_startup: bool,
    pub skipped_update: Option<String>,
    pub download_updates_in_background: bool,
    pub pomodoro_minutes: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            remember_shelf: false,
            live_notifications: false,
            notification_allow: Vec::new(),
            notification_mute: Vec::new(),
            shape_mode: ShapeMode::FloatingPill,
            material_mode: MaterialMode::LiquidGlass,
            live_backdrop_capture: true,
            glass_refraction_strength: 1.0,
            glass_chromatic_aberration: 0.75,
            glass_bevel_px: 10.0,
            glass_thickness: 9.0,
            hide_in_fullscreen: true,
            cursor_yield: true,
            auto_hide_when_idle: true,
            follow_mouse_monitor: false,
            preferred_monitor: String::new(),
            pin_hotkey: false,
            mic_hotkey: false,
            notes_hotkey: false,
            hook_port: 47329,
            vinyl_artwork: false,
            magnetic_reach: true,
            run_at_startup: false,
            skipped_update: None,
            download_updates_in_background: false,
            pomodoro_minutes: 25,
        }
    }
}

impl Config {
    pub fn app_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Pillfer")
    }

    pub fn config_path() -> PathBuf {
        Self::app_dir().join("config.toml")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str::<Config>(&text).unwrap_or_default(),
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save();
                cfg
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let dir = Self::app_dir();
        fs::create_dir_all(&dir)?;
        let path = Self::config_path();
        let tmp = dir.join("config.toml.tmp");
        let serialized = toml::to_string_pretty(self)?;
        fs::write(&tmp, serialized)?;
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let cfg = Config {
            shape_mode: ShapeMode::MacBookNotch,
            material_mode: MaterialMode::Obsidian,
            glass_refraction_strength: 1.25,
            preferred_monitor: "DISPLAY2".into(),
            skipped_update: Some("v0.2.9".into()),
            download_updates_in_background: true,
            follow_mouse_monitor: true,
            ..Config::default()
        };
        let s = toml::to_string_pretty(&cfg).unwrap();
        let parsed: Config = toml::from_str(&s).unwrap();
        assert!(parsed.follow_mouse_monitor);
        assert_eq!(parsed.preferred_monitor, "DISPLAY2");
        assert_eq!(parsed.skipped_update.as_deref(), Some("v0.2.9"));
        let legacy: Config = toml::from_str("language = \"vi\"").unwrap();
        assert_eq!(legacy.skipped_update, None);
        assert!(parsed.download_updates_in_background);
        assert!(!legacy.download_updates_in_background);
        assert_eq!(parsed.shape_mode, ShapeMode::MacBookNotch);
        assert_eq!(parsed.material_mode, MaterialMode::Obsidian);
        assert!((parsed.glass_refraction_strength - 1.25).abs() < 1e-5);
    }
}
