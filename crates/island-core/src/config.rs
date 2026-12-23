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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Crystal,
    Midnight,
    Frosted,
    Amber,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Crystal, Self::Midnight, Self::Frosted, Self::Amber];

    pub fn key(self) -> &'static str {
        match self {
            Self::Crystal => "theme_crystal",
            Self::Midnight => "theme_midnight",
            Self::Frosted => "theme_frosted",
            Self::Amber => "theme_amber",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: String,
    pub quick_tools: Vec<crate::quick::Tool>,
    pub theme: Theme,
    pub compact_extra_width: u8,
    pub alternate_palette: bool,
    pub alternate_ocr: bool,
    // Registration belongs to the current Windows session, not user preferences.
    #[serde(skip)]
    pub palette_unavailable: bool,
    #[serde(skip)]
    pub ocr_unavailable: bool,
    pub weather_coordinates: Option<[f64; 2]>,
    pub calendar_file: Option<PathBuf>,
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
    pub agent_enabled: bool,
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
            quick_tools: crate::quick::Tool::DEFAULTS.to_vec(),
            theme: Theme::Crystal,
            compact_extra_width: 0,
            alternate_palette: false,
            alternate_ocr: false,
            palette_unavailable: false,
            ocr_unavailable: false,
            weather_coordinates: None,
            calendar_file: None,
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
            agent_enabled: false,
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
    pub fn palette_keys(&self) -> &'static str {
        if self.alternate_palette { "Ctrl+Alt+Space" } else { "Alt+Space" }
    }

    pub fn ocr_keys(&self) -> &'static str {
        if self.alternate_ocr { "Ctrl+Alt+O" } else { "Ctrl+Shift+O" }
    }

    pub fn edit_quick_tool(&mut self, tool: crate::quick::Tool, delta: i8) {
        let pins = &mut self.quick_tools;
        match pins.iter().position(|t| *t == tool) {
            Some(i) if delta == 0 => { pins.remove(i); }
            None if delta == 0 => pins.push(tool),
            Some(i) => {
                let dest = i.saturating_add_signed(delta as isize).min(pins.len()-1);
                pins.remove(i);
                pins.insert(dest, tool);
            }
            None => {}
        }
    }

    pub fn apply_theme(&mut self, theme: Theme) {
        self.theme = theme;
        let (material, strength, chroma, bevel, thickness) = match theme {
            Theme::Crystal => (MaterialMode::LiquidGlass, 1., 0.75, 10., 9.),
            Theme::Midnight => (MaterialMode::Obsidian, 0., 0., 6., 4.),
            Theme::Frosted => (MaterialMode::LiquidGlass, 0.45, 0.2, 14., 16.),
            Theme::Amber => (MaterialMode::LiquidGlass, 0.72, 0.35, 9., 12.),
        };
        self.material_mode = material;
        self.glass_refraction_strength = strength;
        self.glass_chromatic_aberration = chroma;
        self.glass_bevel_px = bevel;
        self.glass_thickness = thickness;
    }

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
            Ok(text) => {
                let mut cfg = toml::from_str::<Config>(&text).unwrap_or_default();
                let mut seen = Vec::new();
                for tool in cfg.quick_tools {
                    if !seen.contains(&tool) { seen.push(tool); }
                }
                cfg.quick_tools = seen;
                cfg
            }
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save();
                cfg
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_in(&Self::app_dir())
    }

    fn save_in(&self, dir: &std::path::Path) -> Result<()> {
        use std::io::Write;
        fs::create_dir_all(dir)?;
        let serialized = toml::to_string_pretty(self)?;
        // A failed replacement must leave the previous settings in place.
        let mut staged = tempfile::NamedTempFile::new_in(dir)?;
        staged.write_all(serialized.as_bytes())?;
        staged.persist(dir.join("config.toml")).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn locked_config_survives_failed_replacement_then_retries() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let mut cfg = Config::default();
        cfg.save_in(dir.path())?;
        let before = fs::read(&path)?;
        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&path)?;
        cfg.run_at_startup = !cfg.run_at_startup;
        assert!(cfg.save_in(dir.path()).is_err());
        assert_eq!(fs::read(&path)?, before);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        drop(lock);
        cfg.save_in(dir.path())?;
        let after: Config = toml::from_str(&fs::read_to_string(path)?)?;
        assert_eq!(after.run_at_startup, cfg.run_at_startup);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn shortcut_failures_are_session_only() {
        let mut cfg = Config::default();
        assert_eq!((cfg.palette_keys(), cfg.ocr_keys()), ("Alt+Space", "Ctrl+Shift+O"));
        cfg.alternate_palette = true;
        cfg.alternate_ocr = true;
        cfg.palette_unavailable = true;
        cfg.ocr_unavailable = true;
        let saved = toml::to_string(&cfg).unwrap();
        assert!(!saved.contains("_unavailable"));
        let next: Config = toml::from_str(&saved).unwrap();
        assert!(!next.palette_unavailable && !next.ocr_unavailable);
        assert_eq!((next.palette_keys(), next.ocr_keys()), ("Ctrl+Alt+Space", "Ctrl+Alt+O"));
    }

    #[test]
    fn theme_presets_roundtrip_without_changing_user_preferences() {
        let mut config = Config { follow_mouse_monitor: true, ..Default::default() };
        for theme in Theme::ALL {
            config.apply_theme(theme);
            let loaded: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
            assert_eq!(loaded.theme, theme);
            assert_eq!(loaded.material_mode == MaterialMode::Obsidian, theme == Theme::Midnight);
            assert!(loaded.follow_mouse_monitor);
            assert_eq!(loaded.glass_thickness, config.glass_thickness);
        }
    }

    #[test]
    fn agent_is_opt_in_even_for_existing_configs() {
        let mut cfg: Config = toml::from_str("hook_port = 40404").unwrap();
        assert!(!Config::default().agent_enabled && !cfg.agent_enabled);
        cfg.agent_enabled = true;
        let restored: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(restored.agent_enabled);
        assert_eq!(restored.hook_port, 40404);
    }

    #[test]
    fn quick_tools_keep_order_and_support_disabling_the_bar() {
        use crate::quick::Tool;
        let mut config: Config = toml::from_str("language = 'vi'").unwrap();
        assert_eq!(config.quick_tools, Tool::DEFAULTS);
        config.edit_quick_tool(Tool::Settings, -4);
        assert_eq!(config.quick_tools[1..], Tool::ALL[..4]);
        config.edit_quick_tool(Tool::Settings, 4);
        config.edit_quick_tool(Tool::Camera, -1);
        config.edit_quick_tool(Tool::Hardware, 0);
        assert_eq!(config.quick_tools[0], Tool::Camera);
        let parsed: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(parsed.quick_tools, config.quick_tools);
        for item in parsed.quick_tools { config.edit_quick_tool(item, 0); }
        assert!(config.quick_tools.is_empty());
        config.edit_quick_tool(Tool::Audio, 0);
        assert_eq!(config.quick_tools, [Tool::Audio]);
        config.edit_quick_tool(Tool::Focus, 0);
        let restored: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored.quick_tools, [Tool::Audio, Tool::Focus]);
    }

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
