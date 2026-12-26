use crate::monitors::{self, Display};
use anyhow::Result;
use island_core::{Config, MaterialMode, ShapeMode};
use island_core::i18n::Locale;
use tray_icon::menu::{CheckMenuItem, IconMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent, TrayIconId};
use windows::Win32::Foundation::POINT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenNotes,
    OpenCamera,
    Theme(island_core::config::Theme),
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
    popup: Option<crate::tray_flyout::Popup>,
    items: TrayItems,
    caffeine: Option<u16>,
    startup_pending: bool,
}

#[derive(Default)]
struct TrayItems {
    actions: Vec<(MenuId, TrayAction)>,
    checks: Vec<(CheckMenuItem, TrayAction)>,
}

impl TrayItems {
    fn build(cfg: &Config, locale: &Locale, displays: &[Display]) -> Result<(Menu, Self)> {
        use TrayAction::*;
        let menu = Menu::new();
        let mut items = Self::default();
        let divider = || menu.append(&PredefinedMenuItem::separator());
        menu.append(&MenuItem::new(concat!("Pillfer v", env!("CARGO_PKG_VERSION")), false, None))?;
        divider()?;
        for (key, action, mods, code) in [
            ("tray_palette", OpenPalette, if cfg.alternate_palette { Modifiers::CONTROL | Modifiers::ALT } else { Modifiers::ALT }, Code::Space),
            ("tray_ocr", TriggerOcr, if cfg.alternate_ocr { Modifiers::CONTROL | Modifiers::ALT } else { Modifiers::CONTROL | Modifiers::SHIFT }, Code::KeyO),
        ] {
            let unavailable = if action == OpenPalette { cfg.palette_unavailable } else { cfg.ocr_unavailable };
            let shortcut = (!unavailable).then(|| Accelerator::new(Some(mods), code));
            let item = IconMenuItem::new(locale.t(key), true, action_icon(action), shortcut);
            items.actions.push((item.id().clone(), action));
            menu.append(&item)?;
        }
        for (key, action) in [("notes", OpenNotes), ("camera", OpenCamera)] {
            let shortcut = (action == OpenNotes && cfg.notes_hotkey)
                .then(|| Accelerator::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyN));
            let item = IconMenuItem::new(locale.t(key), true, action_icon(action), shortcut);
            items.actions.push((item.id().clone(), action));
            menu.append(&item)?;
        }
        divider()?;
        let themes = Submenu::new(locale.t("customize"), true);
        for theme in island_core::config::Theme::ALL {
            let item = CheckMenuItem::new(locale.t(theme.key()), true, false, None);
            themes.append(&item)?;
            items.checks.push((item, Theme(theme)));
        }
        menu.append(&themes)?;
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
            if (!cfg!(debug_assertions) || !cfg.agent_enabled) && matches!(action, DemoSplit | DemoPermission) {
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

// The receiver is global. Consume a burst once and anchor at the last release
// for our icon, so a double click cannot create two DirectComposition windows.
fn popup_anchor(id: &TrayIconId, events: impl Iterator<Item = TrayIconEvent>) -> Option<POINT> {
    events.filter_map(|event| match event {
        TrayIconEvent::Click {
            id: target, position, button: MouseButton::Left | MouseButton::Right,
            button_state: MouseButtonState::Up, ..
        } if &target == id => Some(POINT { x: position.x as i32, y: position.y as i32 }),
        _ => None,
    }).last()
}

#[test]
fn both_tray_buttons_open_the_same_popup_on_release() {
    use tray_icon::{Rect, dpi::PhysicalPosition};
    let icon = TrayIconId::new("pillfer");
    let click = |button, button_state, x| TrayIconEvent::Click {
        id: icon.clone(), position: PhysicalPosition::new(x, 1030.),
        rect: Rect::default(), button, button_state,
    };
    for button in [MouseButton::Left, MouseButton::Right] {
        let down = click(button, MouseButtonState::Down, 12.);
        let up = click(button, MouseButtonState::Up, -24.);
        assert!(popup_anchor(&icon, [down].into_iter()).is_none());
        assert!(popup_anchor(&TrayIconId::new("other"), [up.clone()].into_iter()).is_none());
        let point = popup_anchor(&icon, [up].into_iter()).unwrap();
        assert_eq!((point.x, point.y), (-24, 1030));
    }
    let release = |button, x| click(button, MouseButtonState::Up, x);
    let batch = [release(MouseButton::Left, 40.), release(MouseButton::Right, 52.),
        release(MouseButton::Middle, 64.)];
    assert_eq!(popup_anchor(&icon, batch.into_iter()).unwrap().x, 52);
}

impl TrayController {
    pub fn new(cfg: &Config, locale: &Locale, displays: &[Display]) -> Result<Self> {
        let (menu, items) = TrayItems::build(cfg, locale, displays)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(false)
            .with_tooltip("Pillfer")
            .with_icon(build_pill_icon()?)
            .build()?;
        let controller = Self { tray, items, popup: None, caffeine: None, startup_pending: false };
        controller.sync_labels(cfg, displays);
        Ok(controller)
    }

    pub fn rebuild(&mut self, cfg: &Config, locale: &Locale, displays: &[Display]) -> Result<()> {
        // A previously presented row may refer to a removed monitor or old DPI.
        self.close_popup();
        let (menu, items) = TrayItems::build(cfg, locale, displays)?;
        self.tray.set_menu(Some(Box::new(menu)));
        self.items = items;
        self.sync_labels(cfg, displays);
        Ok(())
    }

    pub fn sync_labels(&self, cfg: &Config, displays: &[Display]) {
        use TrayAction::*;
        for (item, action) in &self.items.checks {
            if *action == ToggleStartup {
                item.set_enabled(!self.startup_pending);
            }
            item.set_checked(match *action {
                Theme(value) => cfg.theme == value,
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

    pub fn startup_pending(&self) -> bool { self.startup_pending }

    pub fn set_startup_pending(&mut self, pending: bool, confirmed: bool) {
        self.startup_pending = pending;
        for (item, action) in &self.items.checks {
            if *action == TrayAction::ToggleStartup {
                item.set_checked(confirmed);
                item.set_enabled(!pending);
            }
        }
    }

    pub fn input(&mut self, msg: &windows::Win32::UI::WindowsAndMessaging::MSG, cfg: &Config) -> bool {
        self.popup.as_mut().is_some_and(|popup| popup.input(msg, cfg))
    }

    pub fn close_popup(&mut self) { self.popup = None; }

    pub fn popup_open(&self) -> bool { self.popup.is_some() }

    pub fn handle_popup(&mut self, cfg: &Config, locale: &Locale, update: bool, displays: &[Display]) -> Option<TrayAction> {
        if let Some(point) = popup_anchor(self.tray.id(), TrayIconEvent::receiver().try_iter().take(64)) {
            self.close_popup();
            self.popup = crate::tray_flyout::Popup::new(point, cfg, update).ok();
            if self.popup.is_none() { self.tray.show_menu(); }
        }
        let popup = self.popup.as_mut()?;
        let action = popup.take_action();
        // Repaint after the caller applies the action to the configuration.
        let fallback = action.is_none() && !popup.closing()
            && popup.tick(cfg, locale, displays, self.caffeine, self.startup_pending).is_err();
        if fallback || popup.closing() {
            self.popup = None;
            if fallback { self.tray.show_menu(); }
        }
        action
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        let id = MenuEvent::receiver().try_recv().ok()?.id;
        self.items.actions.iter().find(|(key, _)| *key == id).map(|(_, action)| *action)
            .or_else(|| self.items.checks.iter().find(|(item, _)| item.id() == &id).map(|(_, action)| *action))
    }
}

fn action_icon(action: TrayAction) -> Option<tray_icon::menu::Icon> {
    // 16-pixel monochrome masks for the native Windows menu.
    let rows: [u16; 16] = match action {
        TrayAction::OpenPalette => [0,0,0x1ff8,0x2004,0x4002,0x5102,0x4882,0x4442,0x4882,0x51f2,0x4002,0x2004,0x1ff8,0,0,0],
        TrayAction::TriggerOcr => [0,0x3c3c,0x4002,0x4002,0x4ff2,0,0x0fc0,0,0x0ff0,0,0x4f82,0x4002,0x4002,0x3c3c,0,0],
        TrayAction::OpenNotes => [0,0x3ffc,0x4002,0x4002,0x4ff2,0x4002,0x4ff2,0x4002,0x4e02,0x4002,0x403e,0x4024,0x4028,0x4030,0x3fe0,0],
        TrayAction::OpenCamera => [0,0x03c0,0x0420,0x381c,0x4002,0x4182,0x4242,0x4422,0x4422,0x4242,0x4182,0x4002,0x4002,0x3ffc,0,0],
        _ => return None,
    };
    let mut pixels = Vec::with_capacity(1024);
    for row in rows {
        for x in 0..16 {
            let alpha = if row & (0x8000 >> x) == 0 { 0 } else { 255 };
            pixels.extend_from_slice(&[103, 110, 120, alpha]);
        }
    }
    tray_icon::menu::Icon::from_rgba(pixels, 16, 16).ok()
}

fn build_pill_icon() -> Result<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - 16.0;
            let py = y as f32 + 0.5 - 16.0;
            // Match the 32px app icon. A neutral rim keeps the black pill visible on dark taskbars.
            let dx = (px.abs() - 7.0).max(0.0);
            let distance = dx.hypot(py);
            let coverage = (8.5 - distance).clamp(0.0, 1.0);
            let rim = (distance - 6.5).clamp(0.0, 1.0);
            let dot = (3.5 - (px + 7.0).hypot(py)).clamp(0.0, 1.0);
            let shade = (153.0 * rim + 255.0 * dot).round() as u8;
            let idx = (y * size + x) * 4;
            rgba[idx..idx + 4].copy_from_slice(&[shade, shade, shade, (coverage * 255.0).round() as u8]);
        }
    }
    Ok(Icon::from_rgba(rgba, size as u32, size as u32)?)
}
