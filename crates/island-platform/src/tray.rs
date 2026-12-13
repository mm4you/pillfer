use crate::monitors::{self, Display};
use anyhow::Result;
use island_core::{Config, MaterialMode, ShapeMode};
use island_core::i18n::Locale;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenPalette,
    TriggerOcr,
    Shape(ShapeMode),
    Material(MaterialMode),
    Language(&'static str),
    ToggleVinyl,
    LiveCapture(bool),
    ToggleAutoHide,
    ToggleTabDodge,
    ToggleFullscreenHide,
    ToggleStartup,
    ToggleNotifications,
    TogglePinHotkey,
    ToggleMicHotkey,
    ToggleNotesHotkey,
    Caffeine(Option<u16>),
    FollowMouse,
    PinMonitor(usize),
    DemoSplit,
    DemoPermission,
    CheckUpdates,
    InstallUpdate,
    OpenReleases,
    OpenConfig,
    Quit,
}

pub struct TrayController {
    tray: TrayIcon,
    items: TrayItems,
    caffeine: Option<u16>,
}

#[derive(Default)]
struct TrayItems {
    actions: Vec<(MenuId, TrayAction)>,
    checks: Vec<(CheckMenuItem, TrayAction)>,
}

impl TrayItems {
    fn build(locale: &Locale, displays: &[Display]) -> Result<(Menu, Self)> {
        use TrayAction::*;
        let menu = Menu::new();
        let mut items = Self::default();
        let divider = || menu.append(&PredefinedMenuItem::separator());
        menu.append(&MenuItem::new(concat!("Pillfer v", env!("CARGO_PKG_VERSION")), false, None))?;
        divider()?;
        for (key, action, mods, code) in [
            ("tray_palette", OpenPalette, Modifiers::ALT, Code::Space),
            ("tray_ocr", TriggerOcr, Modifiers::CONTROL | Modifiers::SHIFT, Code::KeyO),
        ] {
            let shortcut = Accelerator::new(Some(mods), code);
            let item = MenuItem::new(locale.t(key), true, Some(shortcut));
            items.actions.push((item.id().clone(), action));
            menu.append(&item)?;
        }
        divider()?;
        for (key, choices) in [
            ("tray_shape", [("pill", Shape(ShapeMode::FloatingPill)), ("notch", Shape(ShapeMode::MacBookNotch))]),
            ("tray_material", [("glass", Material(MaterialMode::LiquidGlass)), ("obsidian", Material(MaterialMode::Obsidian))]),
            ("tray_background", [("live", LiveCapture(true)), ("wallpaper", LiveCapture(false))]),
        ] {
            let submenu = Submenu::new(locale.t(key), true);
            for (label, action) in choices {
                let item = CheckMenuItem::new(locale.t(label), true, false, None);
                submenu.append(&item)?;
                items.checks.push((item, action));
            }
            menu.append(&submenu)?;
        }
        for (key, action) in [
            ("tray_vinyl", ToggleVinyl),
            ("tray_auto", ToggleAutoHide),
            ("tray_dodge", ToggleTabDodge),
            ("tray_full", ToggleFullscreenHide),
            ("tray_notice", ToggleNotifications),
            ("tray_start", ToggleStartup),
        ] {
            let item = CheckMenuItem::new(locale.t(key), true, false, None);
            menu.append(&item)?;
            items.checks.push((item, action));
            if action == ToggleVinyl {
                divider()?;
            }
        }
        divider()?;
        let shortcuts = Submenu::new(locale.t("shortcuts"), true);
        for (label, action) in [("tray_pin", TogglePinHotkey), ("tray_mic", ToggleMicHotkey), ("tray_notes", ToggleNotesHotkey)] {
            let item = CheckMenuItem::new(locale.t(label), true, false, None);
            shortcuts.append(&item)?;
            items.checks.push((item, action));
        }
        menu.append(&shortcuts)?;
        let caffeine = Submenu::new(locale.t("awake"), true);
        for (key, duration) in [("off", None), ("awake_until", Some(0)), ("awake_30", Some(30)),
            ("awake_60", Some(60)), ("awake_120", Some(120))] {
            let item = CheckMenuItem::new(locale.t(key), true, false, None);
            caffeine.append(&item)?;
            items.checks.push((item, Caffeine(duration)));
        }
        menu.append(&caffeine)?;
        let monitors = Submenu::new(locale.t("tray_monitor"), true);
        let follow = CheckMenuItem::new(locale.t("tray_follow"), true, false, None);
        monitors.append(&follow)?;
        items.checks.push((follow, FollowMouse));
        monitors.append(&PredefinedMenuItem::separator())?;
        for (index, display) in displays.iter().enumerate() {
            let r = display.rect;
            let number = display.name.strip_prefix(r"\\.\DISPLAY").and_then(|s| s.parse::<usize>().ok()).unwrap_or(index + 1);
            let mut label = format!("{} {}  ({} × {})", locale.t("tray_monitor"), number, r.right - r.left, r.bottom - r.top);
            if display.primary {
                label.push_str(&format!(" · {}", locale.t("tray_primary")));
            }
            let item = CheckMenuItem::new(label, true, false, None);
            monitors.append(&item)?;
            items.checks.push((item, PinMonitor(index)));
        }
        menu.append(&monitors)?;
        let language = Submenu::new(locale.t("language"), true);
        for (key, code) in [("auto", "auto"), ("lang_vi", "vi"), ("lang_en", "en")] {
            let item = CheckMenuItem::new(locale.t(key), true, false, None);
            language.append(&item)?;
            items.checks.push((item, Language(code)));
        }
        menu.append(&language)?;
        for (key, action) in [
            ("tray_check_updates", CheckUpdates),
            ("tray_install_update", InstallUpdate),
            ("tray_releases", OpenReleases),
            ("tray_config", OpenConfig),
            ("tray_demo_split", DemoSplit),
            ("tray_demo_perm", DemoPermission),
            ("tray_quit", Quit),
        ] {
            if !cfg!(debug_assertions) && matches!(action, DemoSplit | DemoPermission) {
                continue;
            }
            if action == Quit {
                divider()?;
            }
            let item = MenuItem::new(locale.t(key), true, None);
            items.actions.push((item.id().clone(), action));
            menu.append(&item)?;
        }
        Ok((menu, items))
    }
}

impl TrayController {
    pub fn new(cfg: &Config, locale: &Locale, displays: &[Display]) -> Result<Self> {
        let (menu, items) = TrayItems::build(locale, displays)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Pillfer")
            .with_icon(build_pill_icon()?)
            .build()?;
        let controller = Self { tray, items, caffeine: None };
        controller.sync_labels(cfg, displays);
        Ok(controller)
    }

    pub fn rebuild(&mut self, cfg: &Config, locale: &Locale, displays: &[Display]) -> Result<()> {
        let (menu, items) = TrayItems::build(locale, displays)?;
        self.tray.set_menu(Some(Box::new(menu)));
        self.items = items;
        self.sync_labels(cfg, displays);
        Ok(())
    }

    pub fn sync_labels(&self, cfg: &Config, displays: &[Display]) {
        use TrayAction::*;
        for (item, action) in &self.items.checks {
            item.set_checked(match *action {
                Shape(value) => cfg.shape_mode == value,
                Material(value) => cfg.material_mode == value,
                LiveCapture(value) => cfg.live_backdrop_capture == value,
                Language(code) => cfg.language == code,
                FollowMouse => cfg.follow_mouse_monitor,
                PinMonitor(index) => !cfg.follow_mouse_monitor && monitors::fixed(displays, cfg) == index,
                ToggleVinyl => cfg.vinyl_artwork,
                ToggleAutoHide => cfg.auto_hide_when_idle,
                ToggleTabDodge => cfg.cursor_yield,
                ToggleFullscreenHide => cfg.hide_in_fullscreen,
                ToggleStartup => cfg.run_at_startup,
                ToggleNotifications => cfg.live_notifications,
                TogglePinHotkey => cfg.pin_hotkey,
                ToggleMicHotkey => cfg.mic_hotkey,
                ToggleNotesHotkey => cfg.notes_hotkey,
                Caffeine(minutes) => self.caffeine == minutes,
                _ => false,
            });
        }
    }

    pub fn set_caffeine(&mut self, minutes: Option<u16>) {
        self.caffeine = minutes;
        for (item, action) in &self.items.checks {
            if let TrayAction::Caffeine(value) = action {
                item.set_checked(*value == minutes);
            }
        }
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        let id = MenuEvent::receiver().try_recv().ok()?.id;
        self.items.actions.iter().find(|(key, _)| *key == id).map(|(_, action)| *action)
            .or_else(|| self.items.checks.iter().find(|(item, _)| item.id() == &id).map(|(_, action)| *action))
    }
}

fn build_pill_icon() -> Result<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - 16.0;
            let py = y as f32 + 0.5 - 16.0;
            // Pitch-black Pillfer capsule (28x15, r=7.5) with crisp left white dot
            let hx = 14.0f32;
            let hy = 7.5f32;
            let r = 7.5f32;
            let qx = px.abs() - hx + r;
            let qy = py.abs() - hy + r;
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            if d <= 0.8 {
                let cov = ((-d + 0.6).clamp(0.0, 1.2) / 1.2).clamp(0.0, 1.0);
                let rim = (1.0 - (d + 0.7).abs() / 1.0).clamp(0.0, 1.0);
                let dot_dist = ((px + 7.5).powi(2) + py.powi(2)).sqrt();
                let dot = ((2.4 - dot_dist) / 1.0).clamp(0.0, 1.0);
                let idx = (y * size + x) * 4;
                let base_r = 12.0 + rim * 64.0;
                let base_g = 13.0 + rim * 68.0;
                let base_b = 16.0 + rim * 76.0;
                rgba[idx] = (base_r * (1.0 - dot) + 252.0 * dot).min(255.0) as u8;
                rgba[idx + 1] = (base_g * (1.0 - dot) + 252.0 * dot).min(255.0) as u8;
                rgba[idx + 2] = (base_b * (1.0 - dot) + 255.0 * dot).min(255.0) as u8;
                rgba[idx + 3] = (cov * 255.0) as u8;
            }
        }
    }
    Ok(Icon::from_rgba(rgba, size as u32, size as u32)?)
}
