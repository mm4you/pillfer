use crate::tray::TrayAction;
use anyhow::Result;
use island_core::{Config, MaterialMode, ShapeMode, Spring, i18n::Locale};
use island_render::ui_pass::flyout::{Flyout, HEIGHT, KEYS, ROW, State, TOP, WIDTH};
use std::time::Instant;
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};
use windows_core::w;

pub struct Popup {
    hwnd: HWND,
    panel: Flyout,
    state: State,
    open: Spring,
    switches: [Spring; 3],
    scale: f32,
    previous: Instant,
    pressed: Option<usize>,
    dirty: bool,
    pub close: bool,
    page: Page,
    last_options: Option<([bool; 7], island_core::config::Theme, Option<u16>)>,
    choices: Vec<Choice>,
    pub action: Option<TrayAction>,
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
        let w = (WIDTH * scale).ceil() as i32;
        let h = (HEIGHT * scale).ceil() as i32;
        let area = info.rcWork;
        anyhow::ensure!(
            area.right - area.left >= w && area.bottom - area.top >= h,
            "Tray menu exceeds work area"
        );
        let from_left = point.x < (area.right + area.left) / 2;
        let from_top = point.y < (area.bottom + area.top) / 2;
        let x = (point.x - if from_left { 0 } else { w }).clamp(area.left, area.right - w);
        let y = (point.y - if from_top { 0 } else { h }).clamp(area.top, area.bottom - h);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                None,
                None,
            )?
        };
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
            state,
            open,
            switches: switches.map(Spring::morph),
            scale,
            previous: Instant::now(),
            pressed: None,
            dirty: true,
            close: false,
            page: Page::Main,
            last_options: None,
            choices: Vec::new(),
            action: None,
        })
    }

    pub fn input(&mut self, msg: &MSG, cfg: &Config) -> bool {
        if msg.hwnd != self.hwnd {
            return false;
        }
        let count = if self.page == Page::Main {
            KEYS.len()
        } else {
            self.choices.len()
        };
        if count == 0 {
            return true;
        }
        let mut segment = None;
        match msg.message {
            WM_KEYDOWN => match msg.wParam.0 {
                27 | 37 if self.page != Page::Main => self.navigate(self.page.parent()),
                27 => self.close = true,
                39 if self.page != Page::Main
                    && self.state.row.is_some_and(|i| {
                        i > 0 && matches!(self.choices.get(i), Some(Choice::Go(_)))
                    }) =>
                {
                    self.activate(cfg, None)
                }
                39 if self.page == Page::Main && self.state.row == Some(9) => {
                    self.navigate(Page::More)
                }
                38 => self.state.row = Some((self.state.row.unwrap_or(0) + count - 1) % count),
                40 => self.state.row = Some(self.state.row.map_or(0, |i| (i + 1) % count)),
                13 => self.activate(cfg, None),
                37 | 39 if self.page == Page::Main && matches!(self.state.row, Some(4 | 5)) => {
                    self.activate(cfg, Some(msg.wParam.0 == 39))
                }
                _ => return false,
            },
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let x = (msg.lParam.0 as i16) as f32 / self.scale;
                let y = ((msg.lParam.0 >> 16) as i16) as f32 / self.scale;
                let index = ((y - TOP) / ROW).floor() as i32;
                self.state.row = (index >= 0 && index < count as i32 && x >= 8. && x < WIDTH - 8.)
                    .then_some(index as usize);
                if x >= WIDTH - 167. {
                    segment = Some(x >= WIDTH - 92.);
                }
                if msg.message == WM_LBUTTONDOWN {
                    self.pressed = self.state.row;
                }
                if msg.message == WM_LBUTTONUP && self.pressed.take() == self.state.row {
                    self.activate(cfg, segment);
                }
            }
            WM_CLOSE | WM_DISPLAYCHANGE | WM_DPICHANGED => self.close = true,
            _ => return false,
        }
        self.dirty = true;
        true
    }

    fn navigate(&mut self, page: Page) {
        self.page = page;
        self.state.row = if page == Page::Main { Some(9) } else { Some(1) };
        self.choices.clear();
        self.state.options.clear();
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
                None => {}
            }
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
            9 => {
                self.navigate(Page::More);
                return;
            }
            _ => Quit,
        });
    }

    pub fn tick(
        &mut self,
        cfg: &Config,
        locale: &Locale,
        displays: &[Display],
        awake: Option<u16>,
    ) -> Result<()> {
        let signature = (
            [
                cfg.live_notifications,
                cfg.run_at_startup,
                cfg.live_backdrop_capture,
                cfg.vinyl_artwork,
                cfg.pin_hotkey,
                cfg.mic_hotkey,
                cfg.notes_hotkey,
            ],
            cfg.theme,
            awake,
        );
        if self.page != Page::Main
            && (self.choices.is_empty() || self.last_options != Some(signature))
        {
            self.last_options = Some(signature);
            let (rows, choices) = self.page.options(cfg, locale, displays, awake);
            if self.state.options != rows {
                self.state.options = rows;
                self.choices = choices;
                self.dirty = true;
            }
        }
        if unsafe { GetForegroundWindow() } != self.hwnd {
            if self.state.open == 0. {
                anyhow::bail!("Tray popup could not acquire focus");
            }
            self.close = true;
            return Ok(());
        }
        let now = Instant::now();
        let dt = now.duration_since(self.previous).as_secs_f32().min(0.05);
        self.previous = now;
        self.open.step(dt);
        self.dirty |= self.state.open != self.open.value;
        self.state.open = self.open.value;
        for (i, target) in values(cfg).into_iter().enumerate() {
            self.switches[i].set_target(target);
            self.switches[i].step(dt);
            self.dirty |= self.state.switches[i] != self.switches[i].value;
            self.state.switches[i] = self.switches[i].value;
        }
        if self.dirty {
            self.dirty = !self.panel.draw(cfg, locale, &self.state)?;
        }
        Ok(())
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
                    t("tray_start"),
                    '\u{E7E8}',
                    Run(ToggleStartup),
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
                    t("tray_pin"),
                    '\u{E718}',
                    Run(TogglePinHotkey),
                    Some(cfg.pin_hotkey),
                );
                add(
                    t("tray_mic"),
                    '\u{E720}',
                    Run(ToggleMicHotkey),
                    Some(cfg.mic_hotkey),
                );
                add(
                    t("tray_notes"),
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
            let (rows, choices) = page.options(&cfg, &locale, &[], Some(30));
            assert!(rows.len() <= KEYS.len());
            assert_eq!(choices[0], Choice::Go(page.parent()));
            for choice in choices.into_iter().skip(1) {
                match choice {
                    Choice::Go(p) => {
                        assert_eq!(p.parent(), page);
                        queue.push(p);
                    }
                    Choice::Run(action) => actions.push(action),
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
    }
}
