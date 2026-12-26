use crate::tray::TrayAction;
use anyhow::Result;
use island_core::{Config, MaterialMode, ShapeMode, Spring, i18n::Locale};
use island_render::ui_pass::flyout::{Flyout, HEIGHT, KEYS, ROW, State, TOP, WIDTH};
use std::time::Instant;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    System::SystemServices::SS_NOTIFY,
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};
use windows_core::w;

struct Placement {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from_left: bool,
    from_top: bool,
}

fn placement(point: POINT, area: RECT, scale: f32) -> Result<Placement> {
    let w = (WIDTH * scale).ceil() as i32;
    let h = (HEIGHT * scale).ceil() as i32;
    anyhow::ensure!(
        w > 0 && h > 0 && area.right - area.left >= w && area.bottom - area.top >= h,
        "Tray menu exceeds work area"
    );
    let from_left = point.x < area.left + (area.right - area.left) / 2;
    let from_top = point.y < area.top + (area.bottom - area.top) / 2;
    let x = (point.x - if from_left { 0 } else { w }).clamp(area.left, area.right - w);
    let y = (point.y - if from_top { 0 } else { h }).clamp(area.top, area.bottom - h);
    Ok(Placement {
        x,
        y,
        w,
        h,
        from_left,
        from_top,
    })
}

pub struct Popup {
    hwnd: HWND,
    panel: Flyout,
    open: Spring,
    switches: [Spring; 3],
    previous: Instant,
    menu: Menu,
}

struct Menu {
    state: State,
    scale: f32,
    presented: Option<f32>,
    parents: Vec<(Page, usize)>,
    pressed: Option<(usize, Option<bool>)>,
    dirty: bool,
    close: bool,
    page: Page,
    last_options: Option<([bool; 8], island_core::config::Theme, Option<u16>)>,
    choices: Vec<Choice>,
    action: Option<TrayAction>,
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn values(cfg: &Config) -> [f32; 3] {
    [
        cfg.auto_hide_when_idle,
        cfg.cursor_yield,
        cfg.hide_in_fullscreen,
    ]
    .map(|v| if v { 1. } else { 0. })
}

fn popup_window(x: i32, y: i32, width: i32, height: i32) -> Result<HWND> {
    Ok(unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            w!(""),
            // Without SS_NOTIFY, STATIC returns HTTRANSPARENT for every row.
            WS_POPUP | WINDOW_STYLE(SS_NOTIFY.0),
            x, y, width, height,
            None, None, None, None,
        )?
    })
}

impl Popup {
    pub fn new(point: POINT, cfg: &Config, update: bool) -> Result<Self> {
        let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dx, mut dy) = (96, 96);
        unsafe {
            GetMonitorInfoW(monitor, &mut info).ok()?;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy)?;
        }
        let scale = dx as f32 / 96.;
        let Placement {
            x,
            y,
            w,
            h,
            from_left,
            from_top,
        } = placement(point, info.rcWork, scale)?;
        let hwnd = popup_window(x, y, w, h)?;
        let panel = match Flyout::new(hwnd, scale) {
            Ok(panel) => panel,
            Err(error) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error);
            }
        };
        let light = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_value::<u32, _>("SystemUsesLightTheme"))
            .unwrap_or(0)
            != 0;
        let switches = values(cfg);
        let state = State {
            row: None,
            options: Vec::new(),
            open: 0.,
            switches,
            light,
            update,
            from_left,
            from_top,
        };
        let mut open = Spring::apple_open(0.);
        open.set_target(1.);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(Self {
            hwnd,
            panel,
            open,
            switches: switches.map(Spring::morph),
            previous: Instant::now(),
            menu: Menu::new(state, scale),
        })
    }

    pub fn closing(&self) -> bool {
        self.menu.close
    }

    pub fn take_action(&mut self) -> Option<TrayAction> {
        self.menu.action.take()
    }

    pub fn input(&mut self, msg: &MSG, cfg: &Config) -> bool {
        msg.hwnd == self.hwnd && self.menu.input(msg, cfg)
    }

    pub fn tick(
        &mut self,
        cfg: &Config,
        locale: &Locale,
        displays: &[Display],
        awake: Option<u16>,
        startup_pending: bool,
    ) -> Result<()> {
        let menu = &mut self.menu;
        menu.refresh(cfg, locale, displays, awake, startup_pending);
        if unsafe { GetForegroundWindow() } != self.hwnd {
            if menu.state.open == 0. {
                anyhow::bail!("Tray popup could not acquire focus");
            }
            menu.close = true;
            return Ok(());
        }
        let now = Instant::now();
        let dt = now.duration_since(self.previous).as_secs_f32().min(0.05);
        self.previous = now;
        self.open.step(dt);
        menu.dirty |= menu.state.open != self.open.value;
        menu.state.open = self.open.value;
        for (i, target) in values(cfg).into_iter().enumerate() {
            self.switches[i].set_target(target);
            self.switches[i].step(dt);
            menu.dirty |= menu.state.switches[i] != self.switches[i].value;
            menu.state.switches[i] = self.switches[i].value;
        }
        if menu.dirty {
            menu.dirty = !self.panel.draw(cfg, locale, &menu.state)?;
            if !menu.dirty {
                menu.presented = Some(menu.state.open);
            }
        }
        Ok(())
    }
}

impl Menu {
    fn new(state: State, scale: f32) -> Self {
        Self {
            state,
            scale,
            presented: None,
            parents: Vec::new(),
            pressed: None,
            dirty: true,
            close: false,
            page: Page::Main,
            last_options: None,
            choices: Vec::new(),
            action: None,
        }
    }

    fn refresh(&mut self, cfg: &Config, locale: &Locale, displays: &[Display], awake: Option<u16>, startup_pending: bool) {
        let signature = (
            [
                cfg.live_notifications,
                cfg.run_at_startup,
                cfg.live_backdrop_capture,
                cfg.vinyl_artwork,
                cfg.pin_hotkey,
                cfg.mic_hotkey,
                cfg.notes_hotkey,
                startup_pending,
            ],
            cfg.theme,
            awake,
        );
        if self.page != Page::Main
            && (self.choices.is_empty() || self.last_options != Some(signature))
        {
            self.last_options = Some(signature);
            let (rows, choices) = self.page.options(cfg, locale, displays, awake, startup_pending);
            if self.state.options != rows || self.choices != choices {
                self.state.options = rows;
                self.choices = choices;
                self.dirty = true;
            }
        }
    }

    fn input(&mut self, msg: &MSG, cfg: &Config) -> bool {
        if matches!(msg.message, WM_CLOSE | WM_DISPLAYCHANGE | WM_DPICHANGED) {
            self.close = true;
            self.pressed = None;
            self.action = None;
            return true;
        }
        if self.close || self.action.is_some() {
            return true;
        }
        if msg.message == WM_KEYDOWN {
            self.pressed = None;
            // A held Enter must not run the first command of a newly opened page.
            if msg.lParam.0 & (1 << 30) != 0 && !matches!(msg.wParam.0, 38 | 40) {
                return true;
            }
            if msg.wParam.0 == 27 || (msg.wParam.0 == 37 && self.page != Page::Main) {
                if self.page == Page::Main {
                    self.close = true;
                } else {
                    self.navigate(self.page.parent());
                }
                return true;
            }
        }
        let Some(open) = self.presented else {
            return true;
        };
        let count = if self.page == Page::Main {
            KEYS.len()
        } else {
            self.choices.len()
        };
        if count == 0 {
            return true;
        }
        match msg.message {
            WM_KEYDOWN => match msg.wParam.0 {
                39 if self.page != Page::Main
                    && self.state.row.is_some_and(|i| {
                        i > 0 && matches!(self.choices.get(i), Some(Choice::Go(_)))
                    }) =>
                {
                    self.activate(cfg, None)
                }
                39 if self.page == Page::Main && self.state.row == Some(9) => {
                    self.activate(cfg, None)
                }
                36 => self.state.row = Some(0),
                35 => self.state.row = Some(count - 1),
                38 => self.state.row = Some((self.state.row.unwrap_or(0) + count - 1) % count),
                40 => self.state.row = Some(self.state.row.map_or(0, |i| (i + 1) % count)),
                13 | 32 => self.activate(cfg, None),
                37 | 39 if self.page == Page::Main && matches!(self.state.row, Some(4 | 5)) => {
                    self.activate(cfg, Some(msg.wParam.0 == 39))
                }
                _ => return false,
            },
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let (zoom, ax, ay) = self.state.transform(open);
                let x = ax + (((msg.lParam.0 as i16) as f32 + 0.5) / self.scale - ax) / zoom;
                let y =
                    ay + ((((msg.lParam.0 >> 16) as i16) as f32 + 0.5) / self.scale - ay) / zoom;
                let index = ((y - TOP) / ROW).floor() as i32;
                self.state.row =
                    (index >= 0 && index < count as i32 && (8. ..WIDTH - 8.).contains(&x))
                        .then_some(index as usize);
                let target = self.state.row.map(|i| {
                    let segment =
                        (self.page == Page::Main && matches!(i, 4 | 5) && x >= WIDTH - 167.)
                            .then_some(x >= WIDTH - 92.);
                    (i, segment)
                });
                if msg.message == WM_LBUTTONDOWN {
                    self.pressed = target;
                }
                if msg.message == WM_LBUTTONUP
                    && let Some(pressed) = self.pressed.take()
                    && Some(pressed) == target
                {
                    self.activate(cfg, pressed.1);
                }
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    fn navigate(&mut self, page: Page) {
        let row = if self
            .parents
            .last()
            .is_some_and(|(parent, _)| *parent == page)
        {
            self.parents.pop().unwrap().1
        } else {
            self.parents.push((self.page, self.state.row.unwrap_or(0)));
            1
        };
        self.page = page;
        self.state.row = Some(row);
        self.choices.clear();
        self.state.options.clear();
        self.presented = None;
        self.pressed = None;
        self.dirty = true;
    }

    fn activate(&mut self, cfg: &Config, segment: Option<bool>) {
        use TrayAction::*;
        let Some(row) = self.state.row else { return };
        if self.page != Page::Main {
            match self.choices.get(row).copied() {
                Some(Choice::Go(page)) => self.navigate(page),
                Some(Choice::Run(action)) => {
                    self.action = Some(action);
                    self.close = !matches!(
                        action,
                        Theme(_)
                            | ToggleVinyl
                            | LiveCapture(_)
                            | ToggleStartup
                            | ToggleNotesHotkey
                            | TogglePinHotkey
                            | ToggleMicHotkey
                    );
                }
                Some(Choice::Unavailable) | None => {}
            }
            return;
        }
        if row == 9 {
            self.navigate(Page::More);
            return;
        }
        self.close = !(4..=8).contains(&row);
        self.action = Some(match row {
            0 => OpenPalette,
            1 => TriggerOcr,
            2 => OpenNotes,
            3 => OpenCamera,
            4 => Shape(
                if segment.unwrap_or(cfg.shape_mode == ShapeMode::FloatingPill) {
                    ShapeMode::MacBookNotch
                } else {
                    ShapeMode::FloatingPill
                },
            ),
            5 => Material(
                if segment.unwrap_or(cfg.material_mode == MaterialMode::LiquidGlass) {
                    MaterialMode::Obsidian
                } else {
                    MaterialMode::LiquidGlass
                },
            ),
            6 => ToggleAutoHide,
            7 => ToggleTabDodge,
            8 => ToggleFullscreenHide,
            10 => Quit,
            _ => return,
        });
    }
}

use crate::monitors::{Display, fixed};
use crate::tray::TrayAction::*;
use island_render::ui_pass::flyout::OptionRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Main,
    More,
    Appearance,
    Keys,
    Awake,
    Screen(usize),
    Language,
    Updates,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Go(Page),
    Run(TrayAction),
    Unavailable,
}

impl Page {
    fn parent(self) -> Page {
        match self {
            Self::Main | Self::More => Self::Main,
            Self::Screen(n) if n > 0 => Self::Screen(n.saturating_sub(8)),
            _ => Self::More,
        }
    }

    fn options(
        self,
        cfg: &Config,
        locale: &Locale,
        displays: &[Display],
        awake: Option<u16>,
        startup_pending: bool,
    ) -> (Vec<OptionRow>, Vec<Choice>) {
        use Choice::{Go, Run};
        let mut rows = Vec::new();
        let mut choices = Vec::new();
        let mut add = |label: String, icon: char, action: Choice, checked: Option<bool>| {
            rows.push(OptionRow {
                label,
                icon,
                checked,
                forward: matches!(action, Go(_)) && !choices.is_empty(),
                shortcut: match action {
                    Run(TogglePinHotkey) => Some("Ctrl+Shift+T"),
                    Run(ToggleMicHotkey) => Some("Ctrl+Shift+M"),
                    Run(ToggleNotesHotkey) => Some("Ctrl+Shift+N"),
                    _ => None,
                },
            });
            choices.push(action);
        };
        let t = |key: &str| locale.t(key).to_owned();
        if self != Self::Main {
            let group = match self {
                Self::More | Self::Main => "tray_more",
                Self::Appearance => "customize",
                Self::Keys => "shortcuts",
                Self::Awake => "awake",
                Self::Screen(_) => "tray_monitor",
                Self::Language => "language",
                Self::Updates => "update_label",
            };
            add(
                format!("{}   ·   {}", t("settings_back"), t(group)),
                '\u{E72B}',
                Go(self.parent()),
                None,
            );
        }
        match self {
            Self::Main => {}
            Self::More => {
                add(t("customize"), '\u{E790}', Go(Self::Appearance), None);
                add(t("shortcuts"), '\u{E765}', Go(Self::Keys), None);
                add(t("awake"), '\u{E706}', Go(Self::Awake), None);
                add(t("tray_monitor"), '\u{E7F4}', Go(Self::Screen(0)), None);
                add(t("language"), '\u{E774}', Go(Self::Language), None);
                add(
                    t("tray_notice"),
                    '\u{EA8F}',
                    Run(ToggleNotifications),
                    Some(cfg.live_notifications),
                );
                add(
                    t(if startup_pending { "startup_applying" } else { "tray_start" }),
                    '\u{E7E8}',
                    if startup_pending { Choice::Unavailable } else { Run(ToggleStartup) },
                    Some(cfg.run_at_startup),
                );
                add(t("update_label"), '\u{E895}', Go(Self::Updates), None);
                add(t("tray_config"), '\u{E713}', Run(OpenConfig), None);
            }
            Self::Appearance => {
                for theme in island_core::config::Theme::ALL {
                    add(
                        t(theme.key()),
                        '\u{E790}',
                        Run(Theme(theme)),
                        Some(cfg.theme == theme),
                    );
                }
                for (key, value) in [("live", true), ("wallpaper", false)] {
                    add(
                        format!("{} · {}", t("tray_background"), t(key)),
                        '\u{E91B}',
                        Run(LiveCapture(value)),
                        Some(cfg.live_backdrop_capture == value),
                    );
                }
                add(
                    t("tray_vinyl"),
                    '\u{E93C}',
                    Run(ToggleVinyl),
                    Some(cfg.vinyl_artwork),
                );
            }
            Self::Keys => {
                add(
                    t("tray_pin_action"),
                    '\u{E718}',
                    Run(TogglePinHotkey),
                    Some(cfg.pin_hotkey),
                );
                add(
                    t("tray_mic_action"),
                    '\u{E720}',
                    Run(ToggleMicHotkey),
                    Some(cfg.mic_hotkey),
                );
                add(
                    t("notes"),
                    '\u{E70B}',
                    Run(ToggleNotesHotkey),
                    Some(cfg.notes_hotkey),
                );
            }
            Self::Awake => {
                for (key, value) in [
                    ("off", None),
                    ("awake_until", Some(0)),
                    ("awake_30", Some(30)),
                    ("awake_60", Some(60)),
                    ("awake_120", Some(120)),
                ] {
                    add(
                        t(key),
                        '\u{E823}',
                        Run(Caffeine(value)),
                        Some(awake == value),
                    );
                }
            }
            Self::Screen(start) => {
                add(
                    t("tray_follow"),
                    '\u{E7C9}',
                    Run(FollowMouse),
                    Some(cfg.follow_mouse_monitor),
                );
                for (index, display) in displays.iter().enumerate().skip(start).take(8) {
                    let r = display.rect;
                    let number = display
                        .name
                        .strip_prefix(r"\\.\DISPLAY")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(index + 1);
                    let primary = if display.primary {
                        format!(" · {}", t("tray_primary"))
                    } else {
                        String::new()
                    };
                    add(
                        format!(
                            "{} {number}   {} × {}{primary}",
                            t("tray_monitor"),
                            r.right - r.left,
                            r.bottom - r.top
                        ),
                        '\u{E7F4}',
                        Run(PinMonitor(index)),
                        Some(!cfg.follow_mouse_monitor && fixed(displays, cfg) == index),
                    );
                }
                if start + 8 < displays.len() {
                    add(
                        t("tray_more_monitors"),
                        '\u{E72A}',
                        Go(Self::Screen(start + 8)),
                        None,
                    );
                }
            }
            Self::Language => {
                for (key, code) in [("auto", "auto"), ("lang_vi", "vi"), ("lang_en", "en")] {
                    add(
                        t(key),
                        '\u{E774}',
                        Run(Language(code)),
                        Some(cfg.language == code),
                    );
                }
            }
            Self::Updates => {
                add(t("tray_check_updates"), '\u{E72C}', Run(CheckUpdates), None);
                add(
                    t("tray_install_update"),
                    '\u{E895}',
                    Run(InstallUpdate),
                    None,
                );
                add(t("tray_releases"), '\u{E8A7}', Run(OpenReleases), None);
            }
        }
        (rows, choices)
    }
}

#[test]
fn options_are_reachable_and_fit_the_flyout() {
    let cfg = Config::default();
    for code in ["en", "vi"] {
        let locale = Locale::load(code, 0);
        let mut queue = vec![Page::More];
        let mut actions = Vec::new();
        while let Some(page) = queue.pop() {
            let (rows, choices) = page.options(&cfg, &locale, &[], Some(30), false);
            assert!(rows.len() <= KEYS.len());
            assert_eq!(choices[0], Choice::Go(page.parent()));
            for choice in choices.into_iter().skip(1) {
                match choice {
                    Choice::Go(p) => {
                        assert_eq!(p.parent(), page);
                        queue.push(p);
                    }
                    Choice::Run(action) => actions.push(action),
                    Choice::Unavailable => panic!("unexpected disabled row"),
                }
            }
        }
        for action in [
            ToggleStartup,
            ToggleNotifications,
            ToggleNotesHotkey,
            ToggleMicHotkey,
            TogglePinHotkey,
            ToggleVinyl,
            LiveCapture(true),
            LiveCapture(false),
            Language("vi"),
            Language("en"),
            Language("auto"),
            FollowMouse,
            Caffeine(Some(30)),
            CheckUpdates,
            InstallUpdate,
            OpenReleases,
            OpenConfig,
        ] {
            assert!(actions.contains(&action));
        }
        for theme in island_core::config::Theme::ALL {
            assert!(actions.contains(&Theme(theme)));
        }
        for confirmed in [false, true] {
            let cfg = Config { run_at_startup: confirmed, ..Config::default() };
            let (rows, choices) = Page::More.options(&cfg, &locale, &[], None, true);
            let row = choices.iter().position(|choice| *choice == Choice::Unavailable).unwrap();
            assert_eq!(rows[row].label, locale.t("startup_applying"));
            assert_eq!(rows[row].checked, Some(confirmed));
            assert!(!choices.contains(&Choice::Run(ToggleStartup)));
        }
    }
}
#[cfg(test)]
mod interaction_tests {
    use super::*;
    use windows::Win32::Foundation::{LPARAM, WPARAM};

    fn menu(scale: f32, left: bool, top: bool, open: f32) -> Menu {
        let mut menu = Menu::new(
            State {
                options: vec![],
                row: None,
                open,
                switches: [0.; 3],
                light: false,
                update: false,
                from_left: left,
                from_top: top,
            },
            scale,
        );
        menu.presented = Some(open);
        menu
    }

    fn key(code: usize) -> MSG {
        MSG {
            message: WM_KEYDOWN,
            wParam: WPARAM(code),
            ..Default::default()
        }
    }

    fn mouse(m: &Menu, message: u32, row: usize, x: f32) -> MSG {
        let (scale, ax, ay) = m.state.transform(m.state.open);
        let screen = |p: f32, a: f32| ((a + (p - a) * scale) * m.scale).floor() as u16 as u32;
        let pos = screen(x, ax) | (screen(TOP + ROW * (row as f32 + 0.5), ay) << 16);
        MSG {
            message,
            lParam: LPARAM(pos as isize),
            ..Default::default()
        }
    }

    #[test]
    fn tray_window_receives_mouse_input() -> Result<()> {
        let cfg = Config::default();
        let expected = [
            Some(OpenPalette), Some(TriggerOcr), Some(OpenNotes), Some(OpenCamera),
            Some(Shape(ShapeMode::FloatingPill)), Some(Material(MaterialMode::LiquidGlass)),
            Some(ToggleAutoHide), Some(ToggleTabDodge), Some(ToggleFullscreenHide), None, Some(Quit),
        ];
        assert_eq!(expected.len(), KEYS.len());
        for dpi in [1., 1.25, 1.5, 2.] {
            // Origin (0,0) makes client and screen coordinates identical.
            let hwnd = popup_window(0, 0, (WIDTH * dpi).ceil() as i32, (HEIGHT * dpi).ceil() as i32)?;
            let result = (|| -> Result<()> {
                for (row, action) in expected.iter().enumerate() {
                    let mut m = menu(dpi, true, true, 1.);
                    let pos = mouse(&m, WM_MOUSEMOVE, row, WIDTH - 130.).lParam;
                    let hit = unsafe { SendMessageW(hwnd, WM_NCHITTEST, None, Some(pos)) };
                    anyhow::ensure!(hit.0 == HTCLIENT as isize, "row {row} at {dpi}: {hit:?}");
                    for kind in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        let mut msg = MSG::default();
                        unsafe {
                            PostMessageW(Some(hwnd), kind, WPARAM(0), pos)?;
                            anyhow::ensure!(PeekMessageW(&mut msg, Some(hwnd), kind, kind, PM_REMOVE).as_bool());
                        }
                        anyhow::ensure!(msg.hwnd == hwnd && m.input(&msg, &cfg));
                    }
                    // Compare the selected command without executing it.
                    anyhow::ensure!(m.action == *action, "row {row} at {dpi}: {:?}", m.action);
                    anyhow::ensure!((m.page == Page::More) == (row == 9));
                }
                Ok(())
            })();
            unsafe { DestroyWindow(hwnd)? };
            result?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "draws into a hidden DirectComposition popup with the hardware driver"]
    fn hidden_hardware_flyout() -> Result<()> {
        let cfg = Config::default();
        let mut frames = 0;
        for dpi in [1., 1.25, 1.5, 2.] {
            let hwnd = popup_window(0, 0, (WIDTH * dpi).ceil() as i32, (HEIGHT * dpi).ceil() as i32)?;
            let result = (|| -> Result<()> {
                let mut panel = Flyout::new(hwnd, dpi)?;
                for code in ["vi", "en"] {
                    let locale = Locale::load(code, 0);
                    for light in [false, true] {
                        let mut m = menu(dpi, light, code == "vi", 1.);
                        m.state.light = light;
                        let mut show = |m: &mut Menu| -> Result<()> {
                            m.refresh(&cfg, &locale, &[], None, false);
                            let start = Instant::now();
                            while !panel.draw(&cfg, &locale, &m.state)? {
                                anyhow::ensure!(
                                    start.elapsed().as_secs() < 2,
                                    "tray frame stalled"
                                );
                                std::thread::sleep(std::time::Duration::from_millis(5));
                            }
                            frames += 1;
                            m.presented = Some(m.state.open);
                            Ok(())
                        };
                        show(&mut m)?;
                        for k in [35, 38, 13] {
                            m.input(&key(k), &cfg);
                        }
                        assert_eq!(m.page, Page::More);
                        assert!(!m.close);
                        show(&mut m)?;
                        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                            m.input(&mouse(&m, msg, 5, 72.), &cfg);
                        }
                        assert_eq!(m.page, Page::Language);
                        show(&mut m)?;
                        m.input(&key(27), &cfg);
                        assert_eq!(m.state.row, Some(5));
                        show(&mut m)?;
                        for k in [36, 40, 40, 39] {
                            m.input(&key(k), &cfg);
                        }
                        assert_eq!(m.page, Page::Keys);
                        show(&mut m)?;
                        assert_eq!(m.state.options[1].shortcut, Some("Ctrl+Shift+T"));
                        assert_eq!(m.state.options[2].shortcut, Some("Ctrl+Shift+M"));
                        assert_eq!(m.state.options[3].shortcut, Some("Ctrl+Shift+N"));
                        m.input(&key(37), &cfg);
                        assert_eq!(m.state.row, Some(2));
                        show(&mut m)?;
                        m.input(&key(37), &cfg);
                        assert_eq!(m.state.row, Some(9));
                        show(&mut m)?;
                        m.input(&key(27), &cfg);
                        assert!(m.close && m.action.is_none());
                    }
                }
                Ok(())
            })();
            unsafe {
                DestroyWindow(hwnd)?;
            }
            result?;
        }
        assert_eq!(frames, 112);
        eprintln!("Presented {frames} hidden hardware tray frames");
        Ok(())
    }

    #[test]
    fn more_stays_open_and_back_restores_the_parent_row() {
        let cfg = Config::default();
        for code in ["vi", "en"] {
            let locale = Locale::load(code, 0);
            for activate in [13, 32, 39] {
                let mut m = menu(1.25, false, false, 1.);
                for k in [38, 40, 35, 38, activate] {
                    assert!(m.input(&key(k), &cfg));
                }
                assert_eq!(m.page, Page::More);
                assert!(!m.close && m.action.is_none());
                m.refresh(&cfg, &locale, &[], None, false);
                m.presented = Some(1.);
                let held = MSG {
                    lParam: LPARAM(1 << 30),
                    ..key(13)
                };
                m.input(&held, &cfg);
                assert_eq!(m.page, Page::More);
                for k in [40, 40, 40, 40, activate] {
                    m.input(&key(k), &cfg);
                }
                assert_eq!(m.page, Page::Language);
                m.refresh(&cfg, &locale, &[], None, false);
                m.presented = Some(1.);
                m.input(&key(37), &cfg);
                assert_eq!((m.page, m.state.row), (Page::More, Some(5)));
                m.refresh(&cfg, &locale, &[], None, false);
                m.presented = Some(1.);
                m.input(&key(27), &cfg);
                assert_eq!((m.page, m.state.row), (Page::Main, Some(9)));
                assert!(!m.close);
                m.input(&key(27), &cfg);
                assert!(m.close && m.action.is_none());
            }
        }
    }

    #[test]
    fn taskbar_edges_and_animated_hit_regions_match_at_each_scale() {
        let cfg = Config::default();
        let locale = Locale::load("vi", 0);
        let work = RECT {
            left: -1872,
            top: -1032,
            right: -48,
            bottom: -48,
        };
        for dpi in [1., 1.25, 1.5, 2.] {
            for (x, y) in [
                (-1900, -1024),
                (-1900, -52),
                (-16, -1024),
                (-16, -52),
                (-1840, -1060),
                (-60, -1060),
                (-1840, -12),
                (-60, -12),
            ] {
                let p = placement(POINT { x, y }, work, dpi).unwrap();
                assert!(
                    p.x >= work.left
                        && p.y >= work.top
                        && p.x + p.w <= work.right
                        && p.y + p.h <= work.bottom
                );
                assert_eq!(p.from_left, x < -960);
                assert_eq!(p.from_top, y < -540);
                for open in [0.12, 0.5, 1., 1.045] {
                    let mut m = menu(dpi, p.from_left, p.from_top, open);
                    for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        m.input(&mouse(&m, msg, 9, 60.), &cfg);
                    }
                    assert_eq!(m.page, Page::More);
                    assert!(!m.close && m.action.is_none());
                    m.refresh(&cfg, &locale, &[], None, false);
                    m.presented = Some(open);
                    for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        m.input(&mouse(&m, msg, 5, 60.), &cfg);
                    }
                    assert_eq!(m.page, Page::Language);
                    m.refresh(&cfg, &locale, &[], None, false);
                    m.presented = Some(open);
                    for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        m.input(&mouse(&m, msg, 2, 60.), &cfg);
                    }
                    assert!(m.close);
                    assert_eq!(m.action, Some(Language("vi")));
                }
            }
        }
        assert!(
            placement(
                POINT::default(),
                RECT {
                    left: 0,
                    top: 0,
                    right: 300,
                    bottom: 200
                },
                1.
            )
            .is_err()
        );
    }

    #[test]
    fn crossed_press_and_display_changes_never_trigger_stale_choices() {
        let cfg = Config::default();
        for msg in [WM_DPICHANGED, WM_DISPLAYCHANGE, WM_CLOSE] {
            let mut m = menu(1.5, true, false, 1.);
            m.input(&mouse(&m, WM_LBUTTONDOWN, 4, 180.), &cfg);
            m.input(&mouse(&m, WM_LBUTTONUP, 4, 270.), &cfg);
            assert!(m.action.is_none());
            m.input(&mouse(&m, WM_LBUTTONDOWN, 9, 60.), &cfg);
            m.input(&mouse(&m, WM_LBUTTONUP, 10, 60.), &cfg);
            assert!(!m.close && m.action.is_none());
            m.input(&mouse(&m, WM_LBUTTONDOWN, 9, 60.), &cfg);
            m.input(&mouse(&m, WM_LBUTTONUP, 9, 60.), &cfg);
            assert_eq!(m.page, Page::More);
            m.input(
                &MSG {
                    message: msg,
                    ..Default::default()
                },
                &cfg,
            );
            assert!(m.close && m.action.is_none());
        }
    }
}
