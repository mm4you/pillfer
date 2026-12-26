use crate::monitors;
use crate::responsiveness::{Progress, Step};
use crate::fullscreen::ensure_topmost;
use crate::fullscreen_probe::FullscreenProbe;
use crate::region_picker::spawn_region_picker;
use crate::tab_guard::{TabGuard, has_top_bar_window_under};
use crate::tray::{TrayAction, TrayController};
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender};
use island_core::ProviderActivity;
use island_core::{
    AgentKind, AgentState, AudioState, BatteryState, BrightnessState, BuiltinCmd, ClipEntry,
    Config, ExpandedTab, HitZone, HitZoneId, IslandCommand, IslandEvent, IslandMode, MaterialMode,
    MediaState, PaletteAction, PaletteIndex, PaletteState, PendingPermission, PillLayout,
    PomodoroState, PrivacyState, STAGE_H, STAGE_W, ShapeMode, Spring, ToastState, ToastText,
    ToolPage, ToolsSubTab, sdf_island,
};
use island_render::Renderer;
use island_render::ui_pass::UiSnapshot;
use std::os::windows::process::CommandExt;
use crate::drop_target;
use island_core::notification::{Banner, Notice, UPDATE_NOTICE_ID, UpdateNotice};
use island_providers::notifications::{Subscription, Update};
use island_core::shelf::{Shelf, SuctionAnimState};
use std::process::Command;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{
    CancelWaitableTimer, CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
    SYNCHRONIZATION_SYNCHRONIZE, TIMER_MODIFY_STATE,
};
use windows::Win32::UI::WindowsAndMessaging::{MsgWaitForMultipleObjectsEx, MWMO_INPUTAVAILABLE, QS_ALLINPUT};
use windows::Win32::Graphics::Gdi::{
    HBRUSH,
    ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, SetCapture, ReleaseCapture, MOD_ALT, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, UnregisterHotKey, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_MENU, VK_RETURN,
    VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryPoint, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWL_EXSTYLE,
    GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HTCLIENT, HTTRANSPARENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, LoadCursorW, MA_ACTIVATE, MA_NOACTIVATE, MSG, PM_REMOVE,
    PeekMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WM_CHAR, WM_COMMAND, EN_CHANGE,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST,
    WM_QUIT, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_core::w;
use crate::launch::{Launches, Target};
use island_core::geometry::SettingsPage;
use island_core::quick::{Edge, EdgeHover};
use island_core::notification::PHOTO_NOTICE_ID;
use crate::imports::{Imports, Source};

const HOTKEY_PALETTE_ID: i32 = 1;
const HOTKEY_OCR_ID: i32 = 2;
const HOTKEY_PIN_ID: i32 = 3;
const HOTKEY_MIC_ID: i32 = 4;
const HOTKEY_NOTES_ID: i32 = 5;

#[derive(Debug, Clone, Copy)]
enum KeyAction {
    Char(char),
    Backspace,
    Left,
    Right,
    Delete,
    Paste,
    Up,
    Down,
    Enter,
    Escape,
}

fn editor_key(queue: &mut Vec<KeyAction>, vk: u16, flags: isize, composing: bool) -> bool {
    if composing { return false; }
    let action = match vk {
        k if k == VK_RETURN.0 => KeyAction::Enter,
        k if k == VK_ESCAPE.0 => KeyAction::Escape,
        k if k == VK_UP.0 => KeyAction::Up,
        k if k == VK_DOWN.0 => KeyAction::Down,
        _ => return false,
    };
    // Consume repeats too, so TranslateMessage cannot produce another return.
    if flags & (1 << 30) == 0 || matches!(action, KeyAction::Up | KeyAction::Down) {
        queue.push(action);
    }
    true
}

struct WindowBridgeState {
    clock_changed: bool,
    layout: PillLayout,
    hit_visible: bool,
    dpi_scale: f32,
    stage_left: i32,
    stage_top: i32,
    hovered: bool,
    tracking_leave: bool,
    cursor_xy: [f32; 2],
    last_cursor_sample: (f32, f32, Instant),
    cursor_speed_px_s: f32,
    drag_vel_x: f32,
    pending_clicks: Vec<(f32, f32)>,
    pending_drag_pos: Option<(f32, f32)>,
    mouse_down: bool,
    selecting_text: bool,
    over_interactive_widget: bool,
    pending_wheel: Vec<([f32; 2], i16)>,
    pending_reposition: bool,
    session: crate::session::Session,
    keyboard_capture_active: bool,
    return_focus: crate::navigation::ReturnFocus,
    text_targets: Vec<HitZone>,
    edit_changed: bool,
    high_surrogate: Option<u16>,
    pending_keys: Vec<KeyAction>,
    pending_drops: Vec<String>,
    pending_drop_origin: Option<[f32; 2]>,
    probe_drop: bool,
    press_origin: Option<(f32, f32)>,
    pending_hotkeys: Vec<i32>,
}

impl WindowBridgeState {
    fn contains_pixel(&self, x: f32, y: f32) -> bool {
        // SV_Position samples at pixel centres, Win32 delivers pixel indices.
        let half = 0.5 / self.dpi_scale;
        self.hit_visible && sdf_island(x + half, y + half, &self.layout) <= 0.
    }

    fn screen_to_stage(&self, [x, y]: [i32; 2]) -> [f32; 2] {
        [(x - self.stage_left) as f32 / self.dpi_scale, (y - self.stage_top) as f32 / self.dpi_scale]
    }

    fn new(dpi_scale: f32, stage_left: i32, stage_top: i32) -> Self {
        Self {
            layout: PillLayout::default(),
            hit_visible: false,
            dpi_scale,
            stage_left,
            stage_top,
            hovered: false,
            tracking_leave: false,
            cursor_xy: [STAGE_W * 0.5, 24.0],
            last_cursor_sample: (STAGE_W * 0.5, 24.0, Instant::now()),
            cursor_speed_px_s: 0.0,
            drag_vel_x: 0.0,
            clock_changed: false,
            pending_clicks: Vec::new(),
            pending_drag_pos: None,
            mouse_down: false,
            selecting_text: false,
            over_interactive_widget: false,
            pending_wheel: Vec::new(),
            pending_reposition: false,
            session: Default::default(),
            keyboard_capture_active: false,
            return_focus: Default::default(),
            text_targets: Vec::new(),
            edit_changed: false,
            high_surrogate: None,
            pending_keys: Vec::new(),
            pending_drops: Vec::new(),
            pending_drop_origin: None,
            probe_drop: false,
            press_origin: None,
            pending_hotkeys: Vec::new(),
        }
    }
}

pub fn run_island_loop(
    mut config: Config,
    event_rx: Receiver<IslandEvent>,
    cmd_tx: Sender<IslandCommand>,
    snapshots: island_providers::Snapshots,
    updates: island_providers::updater::UpdateChecks,
) -> Result<Option<island_providers::updater::UpdateAction>> {
    let progress = Progress::start();
    let ole = drop_target::Apartment::init().ok();
    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }?.into();
    let class_name = w!("PillferOverlayClass");

    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }?,
        hbrBackground: HBRUSH::default(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let mut displays = monitors::enumerate()?;
    let mut current_display = monitors::initial(&displays, &config);
    let mut follow = monitors::Follow::default();
    let init_dpi = displays[current_display].scale();
    let (init_left, init_top) = displays[current_display].origin(STAGE_W, init_dpi);
    let phys_w = (STAGE_W * init_dpi).round() as i32;
    let phys_h = (STAGE_H * init_dpi).round() as i32;

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class_name,
            w!("Pillfer"),
            WS_POPUP,
            init_left,
            init_top,
            phys_w,
            phys_h,
            None,
            None,
            Some(hinst),
            None,
        )?
    };
    let mut is_clickthrough = true;

    // Recompute using actual per-window DPI after creation
    let mut mon_rect = displays[current_display].rect;
    let dpi_scale = window_scale(hwnd, init_dpi);
    let (stage_left, stage_top) = displays[current_display].origin(STAGE_W, dpi_scale);
    let phys_w = (STAGE_W * dpi_scale).round() as i32;
    let phys_h = (STAGE_H * dpi_scale).round() as i32;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            stage_left,
            stage_top,
            phys_w,
            phys_h,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }

    let mut bridge = Box::new(WindowBridgeState::new(dpi_scale, stage_left, stage_top));
    let registration = ole.as_ref().and_then(|_| drop_target::Registration::new(hwnd).ok());
    unsafe {
        if registration.is_none() {
            tracing::warn!("OLE unavailable, using WM_DROPFILES");
            DragAcceptFiles(hwnd, true);
        }
        config.palette_unavailable = !register_action(hwnd, true, config.alternate_palette);
        config.ocr_unavailable = !register_action(hwnd, false, config.alternate_ocr);
        if config.notes_hotkey && !set_shortcut(hwnd, HOTKEY_NOTES_ID, b'N', true) {
            config.notes_hotkey = false;
            tracing::warn!("Ctrl+Shift+N unavailable");
        }
        if config.mic_hotkey && !set_shortcut(hwnd, HOTKEY_MIC_ID, b'M', true) {
            config.mic_hotkey = false;
            tracing::warn!("Ctrl+Shift+M unavailable");
        }
        if config.pin_hotkey && !set_shortcut(hwnd, HOTKEY_PIN_ID, b'T', true) {
            config.pin_hotkey = false;
            tracing::warn!("Ctrl+Shift+T unavailable");
        }
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut *bridge as *mut WindowBridgeState) as isize,
        );
    }

    let _session_registration = crate::session::Registration::new(hwnd);
    let mon_w = mon_rect.right - mon_rect.left;
    let mon_h = mon_rect.bottom - mon_rect.top;
    progress.mark(Step::Graphics);
    let mut renderer = Renderer::new(
        hwnd,
        mon_w,
        mon_h,
        stage_left - mon_rect.left,
        stage_top - mon_rect.top,
        stage_left,
        stage_top,
        dpi_scale,
        config.live_backdrop_capture,
    )?;

    let ui_language = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    let mut locale = island_core::i18n::Locale::load(&config.language, ui_language);
    if let Ok(registered) = island_providers::system::startup_registered() {
        config.run_at_startup = registered;
    }
    let mut tray = TrayController::new(&config, &locale, &displays)?;
    let toggle_startup = |tray: &mut TrayController, confirmed: bool| {
        if !tray.startup_pending() {
            let pending = cmd_tx.send(IslandCommand::SetStartup(!confirmed)).is_ok();
            tray.set_startup_pending(pending, confirmed);
        }
    };
    let mut slider_motion = island_core::spring::SliderMotion::default();
    let mut wheel = Wheel::default();
    let mut active_drag_zone: Option<SliderDrag> = None;

    // Application state (env overrides let preview captures inspect Expanded/Notch/Tools without mutating config)
    let start_tools = std::env::var("PILLFER_START_TOOLS").ok().as_deref() == Some("1");
    let start_expanded = start_tools
        || std::env::var("PILLFER_START_EXPANDED").ok().as_deref() == Some("1")
        || std::env::var("AETHER_START_EXPANDED").ok().as_deref() == Some("1");
    if std::env::var("PILLFER_START_NOTCH").ok().as_deref() == Some("1")
        || std::env::var("AETHER_START_NOTCH").ok().as_deref() == Some("1")
    {
        config.shape_mode = ShapeMode::MacBookNotch;
    }
    let mut mode = if start_expanded {
        IslandMode::Expanded
    } else {
        IslandMode::Idle
    };
    let mut tab = if start_tools {
        ExpandedTab::Tools
    } else {
        ExpandedTab::Media
    };
    let mut tools_sub = ToolsSubTab::Shelf;
    let mut hardware: Option<island_providers::hardware::Monitor> = None;
    let mut drive_page = 0usize;
    let mut booth = island_providers::booth::Booth::default();
    let mut note_input = crate::note_input::NoteInput::new(hwnd)?;
    let mut note_focused = false;
    let mut editing_palette = false;
    let mut note_anchor = None;
    let mut notes = island_core::notes::Notes::load(Config::app_dir().join("notes.md"));
    let mut shelf_page = ToolPage::default();
    let mut clips_page = ToolPage::default();
    let mut media = MediaState::default();
    let mut audio = AudioState::default();
    let mut audio_route = 0;
    let mut presented_route = 0;
    let mut outputs = island_core::audio_output::OutputPanel::default();
    let mut mic_muted = None;
    let mut caffeine = island_providers::system::Caffeine::default();
    let mut displayed_awake_seconds = None;
    let mut privacy = PrivacyState::default();
    let mut battery = BatteryState::default();
    let mut clock = IdleClock::default();
    let mut brightness = BrightnessState::default();
    let mut brightness_revision = 0u64;
    let mut mixer_brightness_visible = false;
    let mut mixer_brightness_pending = false;
    let mut agents = AgentState::default();
    let mut shelf = Shelf::default();
    let mut imports = Imports::default();
    if config.remember_shelf && !imports.submit(&mut shelf, Source::Restore, Vec::new()) {
        tracing::warn!("Could not start shelf restore");
    }
    let mut suction: Option<SuctionAnimState> = None;
    let mut shelf_changed = false;
    let mut persisted = config.remember_shelf;
    let mut shelf_drag: Option<(u64, f32, f32)> = None;
    let mut clips: Vec<ClipEntry> = Vec::new();
    let mut stopwatch = island_core::clocks::Watch::default();
    let mut stopwatch_secs = 0;
    let mut pomodoro = PomodoroState::new(config.pomodoro_minutes);
    let mut palette_index = PaletteIndex::builtins(&locale);
    let (apps_tx, apps_rx) = crossbeam_channel::bounded(1);
    if let Err(err) = std::thread::Builder::new().name("pillfer-shortcuts".into()).spawn(move || {
        let _ = apps_tx.send(PaletteIndex::scan_apps());
    }) {
        tracing::warn!("Shortcut indexing unavailable: {err}");
    }
    let mut apps_pending = true;
    let mut palette = PaletteState {
        query: String::new(),
        results: palette_index.search("", &locale),
        selected: 0,
    };
    let mut launches = Launches::default();
    let mut messages = island_core::feedback::Feedback::default();
    if config.palette_unavailable || config.ocr_unavailable {
        let keys = match (config.palette_unavailable, config.ocr_unavailable) {
            (true, true) => format!("{} · {}", config.palette_keys(), config.ocr_keys()),
            (true, false) => config.palette_keys().into(),
            _ => config.ocr_keys().into(),
        };
        messages.push(ToastState {
            error: true, title: ToastText::Key("key_unavailable"),
            body: keys.into(), remaining_sec: 4.,
        });
    }
    let mut toast_elapsed = 0.;
    let mut copy_feedback = None;
    let mut pressed_zone = None;
    let mut transition_click = None;
    let mut suppress_release = false;
    let mut hit_zones: Vec<HitZone> = Vec::with_capacity(32);
    let (ocr_tx, ocr_rx) = crossbeam_channel::unbounded::<(i32, i32, i32, i32)>();
    let (file_pick_tx, file_pick_rx) = crossbeam_channel::unbounded::<Vec<String>>();

    // Springs
    let init_notch = if config.shape_mode == ShapeMode::MacBookNotch {
        1.0
    } else {
        0.0
    };
    let init_mat = if config.material_mode == MaterialMode::Obsidian {
        1.0
    } else {
        0.0
    };

    let mut sp_width = Spring::apple_open(102.0);
    let mut sp_height = Spring::apple_open(26.0);
    let mut sp_top_y = Spring::morph(if config.shape_mode == ShapeMode::MacBookNotch {
        0.0
    } else {
        4.0
    });
    let mut sp_radius = Spring::apple_open(13.0);
    let mut sp_notch = Spring::morph(init_notch);
    let mut sp_mat = Spring::morph(init_mat);
    let mut sp_expand = Spring::morph(0.0);
    let mut sp_compact = Spring::morph(0.0);
    let mut sp_sub_x = Spring::metaball(STAGE_W * 0.5 + 88.0);
    let mut sp_sub_r = Spring::metaball(0.0);
    let mut sp_yield = Spring::morph(1.0);
    let mut sp_cur_light = Spring::morph(0.0);
    let mut sp_vol_hud = Spring::morph(0.0);
    let mut sp_reach_x = Spring::morph(0.0);
    let mut sp_reach_y = Spring::morph(0.0);
    // Water-droplet ("giọt nước rơi tỏm xuống") spring: starts at 0.0 -> drops to 1.0 on launch
    let mut sp_drop = Spring::new(0.0, 290.0, 18.5);

    let start_instant = Instant::now();
    let mut weather = None;
    let mut meeting_id = 0x8000_0000u32;
    let mut banner = Banner::default();
    let mut update_banner = Banner::default();
    let mut shelf_zip_busy = false;
    let mut image_busy = false;
    let mut export_feedback = None;
    let mut settings = SettingsPage::Home;
    let mut quick_hover = island_core::quick::Hover::default();
    let mut edge_hover = EdgeHover::default();
    let mut edge_motion = island_core::quick::EdgeMotion::default();
    let mut presented_edge = None;
    let mut edges_enabled = false;
    let mut edge_brightness = EdgeBrightness::default();
    let mut quick_monitor: Option<island_providers::hardware::Monitor> = None;
    let mut shortcut_error = false;
    use island_providers::share::{self, Share};
    let mut share_pending = None;
    let mut sharing: Option<Share> = None;
    let mut available_update: Option<island_providers::updater::Update> = None;
    let mut deferred_update = None;
    let mut staging_update: Option<(String, Receiver<Result<()>>)> = None;
    let mut installing: Option<island_providers::updater::UpdateInstall> = None;
    let mut installed_update = None;
    let mut download_percent = None;
    let mut subscription: Option<Subscription> = None;
    let mut start_listener = config.live_notifications.then_some(false);
    let welcome_until = Instant::now() + Duration::from_secs(4);
    let mut last_hover_at: Option<Instant> = None;
    let mut last_frame = Instant::now();
    let mut last_timer_tick = last_frame;
    let mut last_pointer = None;
    let mut last_feedback = (false, false, false);
    let mut presented_notice = None;
    let mut frame_zones = Vec::with_capacity(32);
    let mut latest = Vec::with_capacity(5);
    let mut fullscreen = FullscreenProbe::start(hwnd);
    let mut last_topmost = Instant::now();
    let mut last_vol_hud_at: Option<Instant> = None;
    let mut prev_lbutton_down = false;
    let mut is_parked = false;
    let mut was_volume_only = false;
    let mut frames = FrameState::default();
    let mut first_frame = true;
    let trace_frames = std::env::var_os("PILLFER_TRACE_FRAMES").is_some();
    let mut frame_sample = Instant::now();
    let mut input_samples = 0u32;
    let mut max_queue_ms = 0u32;
    let mut max_render_us = 0u64;
    let mut presentations = 0u32;
    let mut trace_state = None;
    let mut trace_view = None;
    let mut capture_start = 0u32;
    let mut dropped = 0u32;
    let mut failed = 0u32;
    let mut activity = ProviderActivity::Idle;
    let mut update_activity = |next| {
        if activity != next {
            activity = next;
            let _ = cmd_tx.send(IslandCommand::SetActivity(next));
        }
    };
    let mut tab_guard = TabGuard::new();
    let mut last_fg_check = None::<Instant>;
    let mut window_under_top = false;
    let animation_timer = AnimationTimer::new();
    let mut navigation = island_core::navigation::Navigation::default();

    tracing::info!("Pillfer overlay loop running (DPI scale: {dpi_scale:.2})");

    'main_loop: loop {
        let mut request_update = false;
        progress.mark(Step::Messages);
        // 1. Pump Win32 messages
        let mut note_activity = false;
        let old_focus = navigation.0;
        let mut keyboard_button = None;
        let mut key_adjustments = Vec::new();
        let mut pin_moves = Vec::new();
        let mut dismiss = false;
        if navigation.0.is_some() && (navigation.selected(&hit_zones).is_none()
            || unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } != hwnd)
        {
            navigation.0 = None;
        }
        let mut msg = MSG::default();
        // Service input and background updates fairly even when either queue floods.
        for _ in 0..128 {
            if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() { break; }
            if trace_frames && matches!(msg.message,
                WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_HOTKEY | WM_KEYDOWN)
            {
                // MSG.time and GetTickCount share a wrapping millisecond clock.
                let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() };
                max_queue_ms = max_queue_ms.max(now.wrapping_sub(msg.time));
                input_samples += 1;
            }
            if msg.message == WM_QUIT {
                if installing.is_some() {
                    continue;
                }
                if !editing_palette { note_input.pull(&mut notes); }
                break 'main_loop;
            }
            if tray.input(&msg, &config) { continue; }
            if matches!(msg.message, WM_LBUTTONDOWN | WM_HOTKEY | WM_MOUSEWHEEL) {
                navigation.0 = None;
                keyboard_button = None;
            }
            if msg.message == WM_KEYDOWN && (msg.hwnd == hwnd || msg.hwnd == note_input.hwnd)
                && mode == IslandMode::Expanded && !note_input.ime.composing.get()
                && !bridge.mouse_down && !is_parked
            {
                use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT, VK_TAB};
                let key = msg.wParam.0 as u16;
                let repeated = msg.lParam.0 & (1 << 30) != 0;
                if key == VK_TAB.0 {
                    let reverse = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                    navigation.advance(&hit_zones, reverse, note_input.active);
                    if navigation.0 == Some(HitZoneId::NoteInput) && note_input.active {
                        navigation.0 = None;
                        note_input.focus();
                    }
                    continue;
                }
                if key == VK_ESCAPE.0 && !note_input.active {
                    if !repeated { dismiss = true; }
                    continue;
                }
                if tab == ExpandedTab::AudioMixer
                    && let Some((target, steps)) = mixer_key(navigation.0, key)
                {
                    key_adjustments.push((target, steps));
                    continue;
                }
                if tab == ExpandedTab::System && settings == SettingsPage::Pins
                    && let Some(edit) = quick_move_key(navigation.0, key)
                {
                    pin_moves.push(edit);
                    continue;
                }
                if navigation.0.is_some() && (key == VK_RETURN.0 || key == VK_SPACE.0) {
                    if !repeated {
                        keyboard_button = navigation.selected(&hit_zones);
                    }
                    continue;
                }
                if key != VK_SHIFT.0 {
                    navigation.0 = None;
                }
            }
            if note_input.active && msg.hwnd == note_input.hwnd {
                if matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                    note_input.ime.finish(note_input.hwnd);
                }
                note_input.route_pointer(&mut msg);
                note_activity |= msg.hwnd == note_input.hwnd;
                if msg.message == WM_KEYDOWN && editor_key(&mut bridge.pending_keys,
                    msg.wParam.0 as u16, msg.lParam.0, note_input.ime.composing.get())
                {
                    continue;
                }
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let interrupted = bridge.session.take_interruption();
        if interrupted {
            bridge.return_focus = Default::default();
            navigation.0 = None;
            keyboard_button = None;
            dismiss = false;
            // Do not resume a camera or file server automatically on unlock.
            sharing = None;
            share_pending = None;
            launches.forget(|_| true);
            booth.interrupt();
            renderer.clear_camera();
            renderer.update_capture(false, false);
            tray.close_popup();
            banner = Banner::default();
            messages = Default::default();
            transition_click = None;
            suppress_release = false;
            shelf_drag = None;
            active_drag_zone = None;
            pressed_zone = None;
            bridge.pending_wheel.clear();
            wheel = Wheel::default();
            bridge.pending_clicks.clear();
            bridge.pending_keys.clear();
            bridge.pending_hotkeys.clear();
            bridge.pending_drag_pos = None;
            bridge.press_origin = None;
            bridge.mouse_down = false;
            bridge.hovered = false;
            if tab == ExpandedTab::Tools && tools_sub == ToolsSubTab::Camera {
                mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
        }
        if bridge.session.take_refresh() {
            bridge.pending_reposition = true;
            renderer.check_device();
            frames = FrameState::default();
            last_frame = Instant::now();
        }
        if !bridge.pending_clicks.is_empty() || !bridge.pending_hotkeys.is_empty() {
            note_input.ime.finish(note_input.hwnd);
        }
        let ime_changed = note_input.ime.changed.replace(false);
        if ime_changed {
            note_input.preview = note_input.ime.preview.take();
        }
        let changed = std::mem::take(&mut bridge.edit_changed);
        let mut request_note_focus = !bridge.pending_clicks.is_empty()
            || bridge.pending_hotkeys.contains(&HOTKEY_NOTES_ID);
        let input_changed = (changed || note_activity || ime_changed) && if editing_palette {
            let before = palette.query.clone();
            let changed = note_input.pull(&mut palette.query);
            if before != palette.query {
                palette.refresh(&palette_index, &locale);
            }
            changed
        } else {
            note_input.pull(&mut notes)
        };
        let mut dirty = input_changed || old_focus != navigation.0 || keyboard_button.is_some() || dismiss
            || !key_adjustments.is_empty()
            || ime_changed
            || bridge.pending_reposition
            || !bridge.pending_clicks.is_empty()
            || !bridge.pending_keys.is_empty()
            || !bridge.pending_hotkeys.is_empty()
            || !bridge.pending_wheel.is_empty()
            || bridge.pending_drag_pos.is_some()
            || active_drag_zone.is_some();
        launches.poll(|target, outcome| {
            use island_core::booth::FileAction;
            let ok = outcome == FileAction::Done;
            match target {
                Target::Photo(path) if booth.saved_photo() == Some(path) => {
                    if outcome == FileAction::Missing {
                        booth.photo_missing();
                    } else {
                        booth.view.open_failed = !ok;
                    }
                    dirty = true;
                }
                Target::Photo(path) if !ok && booth.hidden_photo() == Some(path) => {
                    let key = if outcome == FileAction::Missing {
                        booth.view.saved = None;
                        "photo_missing"
                    } else { "photo_open_failed" };
                    messages.push(ToastState {
                        error: true, title: ToastText::Key("camera"),
                        body: ToastText::Key(key), remaining_sec: 3.,
                    });
                    dirty = true;
                }
                Target::Photo(_) => {}
                _ if !ok => {
                    let (title, key) = match target {
                        Target::Folder(_) => (ToastText::Key("shelf_open_folder"), "shell_open_failed"),
                        Target::Notification { app, .. } => (app.clone().into(), "notice_launch_failed"),
                        _ => ("Pillfer".into(), "shell_open_failed"),
                    };
                    messages.push(ToastState {
                        error: true,
                        title, body: ToastText::Key(key),
                        remaining_sec: 4.0,
                    });
                    dirty = true;
                }
                _ => {}
            }
        });
        let mut refreshed_outputs = None;
        let mut refreshed_sessions = None;
        let mut brightness_reply = None;
        // Use wall time for the timer, not the animation step (capped at 50 ms).
        let tick = Instant::now();
        let previous_secs = pomodoro.remaining_secs;
        if pomodoro.tick(tick.duration_since(last_timer_tick).as_secs_f32()) {
            messages.push(ToastState {
                error: false,
                title: ToastText::Key("focus_done"),
                body: ToastText::Template("completed", "mins", config.pomodoro_minutes.to_string()),
                remaining_sec: 4.0,
            });
        }

        last_timer_tick = tick;
        dirty |= previous_secs != pomodoro.remaining_secs;
        progress.mark(Step::Events);
        if apps_pending {
            match apps_rx.try_recv() {
                Ok(apps) => {
                    // Preserve the displayed results until the next edit, so indexes
                    // cannot change under an in-flight click or a pending lookup.
                    palette_index.install_apps(apps, &locale);
                    apps_pending = false;
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => apps_pending = false,
                Err(crossbeam_channel::TryRecvError::Empty) => {}
            }
        }
        // 2. Drain provider events
        snapshots.take_into(&mut latest);
        for ev in latest.drain(..).chain(event_rx.try_iter().take(128)) {
            dirty |= match &ev {
                // The visible player already schedules continuous frames below.
                // A late spectrum sample must not wake a static notification.
                IslandEvent::SpectrumUpdated(_) => false,
                // Compare rows after resolving the route and drag below.
                IslandEvent::AudioSessionsUpdated(..)
                | IslandEvent::BatteryUpdated(_)
                | IslandEvent::PrivacyUpdated(_) => false,
                IslandEvent::BrightnessUpdated(..) if presented_edge == Some(Edge::Brightness) => true,
                IslandEvent::ClipboardUpdated(_) | IslandEvent::BrightnessUpdated(..) => {
                    mode == IslandMode::Expanded
                }
                _ => true,
            };
            match ev {
                IslandEvent::LookupResult(id, answer) => {
                    if let Some(entry) = palette.results.iter_mut().find(|e| matches!(e.action, PaletteAction::Waiting(request) if request == id)) {
                        if let Some(result) = answer {
                            entry.title = result.text.clone();
                            entry.subtitle = format!("{} · {}",result.source,locale.t("copy"));
                            entry.action = PaletteAction::CopyText(result.text);
                        } else {
                            entry.title = locale.t("lookup_failed").into();
                            entry.subtitle.clear();
                            entry.action = PaletteAction::Noop;
                        }
                    }
                }
                IslandEvent::Weather(current) => weather = current,
                IslandEvent::Meeting { title, starts, url } => {
                    meeting_id = meeting_id.wrapping_add(1);
                    banner.push(island_core::notification::Notice {
                        id: meeting_id,
                        app_id: String::new(),
                        app: format!("{} · {starts}", locale.t("calendar")),
                        title,
                        body: if url.is_some() { locale.t("join_meeting").into() } else { starts },
                        meeting_url: url,
                        created_ticks: 0,
                        update: None,
                    });
                }
                IslandEvent::MediaUpdated(m) => {
                    renderer.retain_artwork(m.artwork_rev);
                    media = m;
                }
                IslandEvent::SpectrumUpdated(spec) => {
                    audio.spectrum = spec;
                }
                IslandEvent::MasterAudioUpdated { route, volume, muted, feedback } => {
                    let switched = route != audio_route;
                    if switched {
                        audio_route = route;
                        audio.sessions.clear();
                        outputs.refresh_apps(0);
                        last_vol_hud_at = None;
                        if matches!(wheel.target, WheelTarget::Master | WheelTarget::App(_)) {
                            wheel = Wheel::default();
                        }
                        if matches!(pressed_zone, Some(HitZoneId::MasterMute | HitZoneId::AppMute(_))) {
                            pressed_zone = None;
                        }
                    } else if feedback && edge_hover.target() != Some(Edge::Volume) {
                        last_vol_hud_at = Some(Instant::now());
                    }
                    if switched || !active_drag_zone.is_some_and(|drag| drag.zone.id == HitZoneId::MasterVolumeBar) {
                        audio.master_volume = volume;
                    }
                    audio.master_muted = muted;
                }
                IslandEvent::AudioSessionsUpdated(route, snapshot) => refreshed_sessions = Some((route, snapshot)),
                IslandEvent::OutputsUpdated(devices) => refreshed_outputs = Some(devices),
                IslandEvent::OutputSwitched(result) => {
                    outputs.switching = false;
                    let until_sec = start_instant.elapsed().as_secs_f32() + 2.6;
                    if !(mode == IslandMode::Expanded && tab == ExpandedTab::AudioMixer) {
                        let (title, body) = match &result {
                            Ok(device) => (ToastText::Key("audio_changed"), device.clone().into()),
                            Err(()) => (ToastText::Key("audio_failed"), ToastText::Key("audio_retry")),
                        };
                        messages.push(ToastState {
                            error: result.is_err(), title, body, remaining_sec: 2.6 });
                    }
                    outputs.feedback = Some((result, until_sec));
                }
                IslandEvent::MicUpdated { muted, feedback } => {
                    mic_muted = muted;
                    if feedback {
                        let key = match muted {
                            Some(true) => "mic_muted",
                            Some(false) => "mic_on",
                            None => "mic_error",
                        };
                        messages.push(ToastState {
                            error: muted.is_none(),
                            title: ToastText::Key(key),
                            body: ToastText::Key("default_mic"),
                            remaining_sec: 2.0,
                        });
                    }
                }
                IslandEvent::PrivacyUpdated(p) => {
                    dirty |= privacy.mic_active != p.mic_active || privacy.cam_active != p.cam_active
                        || (mode == IslandMode::Expanded && tab == ExpandedTab::System
                            && settings == SettingsPage::Home && hardware.is_none() && privacy != p);
                    privacy = p;
                }
                IslandEvent::BatteryUpdated(b) => {
                    let panel = (mode == IslandMode::Expanded
                        && (tab != ExpandedTab::System || settings == SettingsPage::Home))
                        .then_some(tab);
                    dirty |= battery_needs_redraw(&battery, &b, quick_hover.is_open(), panel);
                    battery = b;
                }
                IslandEvent::BrightnessUpdated(revision, ticket, br) => {
                    if revision == brightness_revision && ticket == edge_brightness.ticket {
                        brightness = br;
                        brightness_reply = Some(ticket);
                        mixer_brightness_pending = false;
                    }
                }
                IslandEvent::ClipboardUpdated(c) => {
                    renderer.retain_thumbnails(&c);
                    clips = c;
                    clips_page = ToolPage::default();
                }
                IslandEvent::StartupChanged(result) => {
                    let failure = match result {
                        Ok(enabled) => {
                            config.run_at_startup = enabled;
                            config.save().err().map(|err| {
                                tracing::warn!("Windows startup changed but settings were not saved: {err}");
                                "startup_save_error"
                            })
                        }
                        Err(()) => Some("startup_error"),
                    };
                    if let Some(key) = failure {
                        messages.push(ToastState {
                            error: true,
                            title: ToastText::Key("tray_start"),
                            body: ToastText::Key(key),
                            remaining_sec: 3.0,
                        });
                    }
                    tray.set_startup_pending(false, config.run_at_startup);
                }
                IslandEvent::ClipboardWritten(ok) => {
                    let now = start_instant.elapsed().as_secs_f32();
                    copy_feedback = Some((ok, now + 1.8));
                    if !(mode == IslandMode::Expanded && tab == ExpandedTab::Tools && matches!(tools_sub, ToolsSubTab::Shelf | ToolsSubTab::Clips | ToolsSubTab::Notes)) {
                        messages.push(ToastState {
                            error: !ok,
                            title: ToastText::Key(if ok { "copied" } else { "copy_error" }),
                            body: ToastText::Key(if ok { "paste_hint" } else { "retry" }),
                            remaining_sec: 1.8,
                        });
                    }
                }
                IslandEvent::ImageExported(result) => {
                    image_busy = false;
                    export_feedback = Some((if result.is_ok() { "image_saved" } else { "image_failed" },
                        start_instant.elapsed().as_secs_f32() + 3.));
                    let failed = result.is_err();
                    let (title, body) = match result {
                        Ok(path) => {
                            imports.submit(&mut shelf, Source::Export, vec![path.to_string_lossy().into_owned()]);
                            ("image_saved", path.file_name().unwrap_or_default().to_string_lossy().into_owned().into())
                        }
                        Err(()) => ("image_failed", ToastText::Key("retry")),
                    };
                    if !(mode == IslandMode::Expanded && tab == ExpandedTab::Tools && tools_sub == ToolsSubTab::Shelf) {
                        messages.push(ToastState {
                            error: failed,
                            title: ToastText::Key(title),
                            body,
                            remaining_sec: 3.,
                        });
                    }
                }
                IslandEvent::ShelfArchiveFinished(result) => {
                    shelf_zip_busy = false;
                    export_feedback = Some((if result.is_ok() { "shelf_zip_done" } else { "shelf_zip_failed" },
                        start_instant.elapsed().as_secs_f32() + 4.));
                    let failed = result.is_err();
                    let (title, body) = match result {
                        Ok(path) => {
                            imports.submit(&mut shelf, Source::Export, vec![path.to_string_lossy().into_owned()]);
                            ("shelf_zip_done", path.file_name().unwrap_or_default().to_string_lossy().into_owned().into())
                        }
                        Err(()) => ("shelf_zip_failed", ToastText::Key("retry")),
                    };
                    if !(mode == IslandMode::Expanded && tab == ExpandedTab::Tools && tools_sub == ToolsSubTab::Shelf) {
                        messages.push(ToastState {
                            error: failed,
                            title: ToastText::Key(title),
                            body,
                            remaining_sec: 4.0,
                        });
                    }
                }
                IslandEvent::OcrCompleted(outcome) => {
                    use island_core::bus::OcrOutcome::*;
                    let (body, error) = match outcome {
                        Empty => (ToastText::Key("ocr_empty"), false),
                        Copied(lines) => (ToastText::Template("ocr_copied", "count", lines.to_string()), false),
                        CopyFailed => (ToastText::Key("ocr_copy_failed"), true),
                        ScanFailed => (ToastText::Key("ocr_failed"), true),
                    };
                    messages.push(ToastState {
                        title: ToastText::Key("ocr"), body, error, remaining_sec: 4.,
                    });
                }
                IslandEvent::AgentCompleted { kind, workspace } => {
                    if !config.agent_enabled { continue; }
                    messages.push(ToastState {
                        error: false,
                        title: ToastText::Template("agent_completed", "name", kind.label().to_owned()),
                        body: workspace.into(),
                        remaining_sec: 3.0,
                    });
                }
                IslandEvent::AgentsUpdated(s) => {
                    if !config.agent_enabled { continue; }
                    agents.sessions = s;
                }
                IslandEvent::PermissionRequested(perm) => {
                    if !config.agent_enabled { continue; }
                    agents.pending_permission = Some(perm);
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Agents;
                }
                IslandEvent::PermissionCleared(id) => {
                    if agents
                        .pending_permission
                        .as_ref()
                        .is_some_and(|p| p.request_id == id)
                    {
                        agents.pending_permission = None;
                    }
                }
            }
        }

        progress.mark(Step::Files);
        // 2b. Handle OCR region results, dropped files, picked files & global hotkeys
        while let Ok((x, y, w, h)) = ocr_rx.try_recv() {
            let _ = cmd_tx.send(IslandCommand::RunOcrRect { x, y, w, h });
        }
        let preview = registration.as_ref().map(|r| r.preview()).unwrap_or_default();
        let drop_ready = preview.count > 0;
        let drop_cursor = bridge.screen_to_stage(preview.screen);
        let mut origin = bridge.pending_drop_origin.take();
        let mut all_new_files = std::mem::take(&mut bridge.pending_drops);
        if let Some(reg) = &registration {
            for batch in reg.drops.try_iter() {
                origin = Some(bridge.screen_to_stage(batch.screen));
                all_new_files.extend(batch.paths);
            }
        }
        while let Ok(picked) = file_pick_rx.try_recv() {
            all_new_files.extend(picked);
        }
        let mut exported = false;
        imports.poll(&mut shelf, |source, added, recent| {
            dirty = true;
            if source == Source::Restore { return; }
            shelf_changed = true;
            if source == Source::Export {
                exported = true;
                return;
            }
            if let Source::Drop(origin) = source
                && recent && !is_parked && !bridge.session.inactive()
            {
                if let Some(point) = origin {
                    suction = Some(SuctionAnimState::new(point, added));
                }
                shelf_page = ToolPage::default();
                mode = IslandMode::Expanded;
                tab = ExpandedTab::Tools;
                tools_sub = ToolsSubTab::Shelf;
                messages.push(ToastState {
                    error: false,
                    title: ToastText::Key("shelf"),
                    body: ToastText::Template("stashed", "count", added.to_string()),
                    remaining_sec: 2.8,
                });
            }
        });
        if exported {
            shelf_page = ToolPage::default();
            shelf.selected.clear();
        }
        if !all_new_files.is_empty() && !imports.submit(&mut shelf, Source::Drop(origin), all_new_files) {
            messages.push(ToastState {
                error: false,
                title: ToastText::Key("shelf"),
                body: ToastText::Key("shelf_busy"),
                remaining_sec: 3.,
            });
            dirty = true;
        }
        for hk in bridge.pending_hotkeys.drain(..) {
            match hk {
                HOTKEY_PALETTE_ID | ALT_PALETTE_ID => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Palette;
                    palette.reopen(&palette_index, &locale);
                    bridge.pending_keys.clear();
                    request_note_focus = true;
                    bridge.return_focus.activate(hwnd);
                }
                HOTKEY_NOTES_ID => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Notes;
                    bridge.return_focus.activate(hwnd);
                }
                HOTKEY_MIC_ID => {
                    let _ = cmd_tx.send(IslandCommand::ToggleMic);
                }
                HOTKEY_PIN_ID => {
                    let (title, body) = match crate::fullscreen::toggle_foreground_pin(hwnd) {
                        Some((true, name)) => ("window_pinned", name.into()),
                        Some((false, name)) => ("window_unpinned", name.into()),
                        None => ("window_pin_failed", ToastText::Key("retry")),
                    };
                    messages.push(ToastState {
                        error: title == "window_pin_failed",
                        title: ToastText::Key(title), body,
                        remaining_sec: 2.5,
                    });
                }
                HOTKEY_OCR_ID | ALT_OCR_ID => {
                    spawn_region_picker(ocr_tx.clone());
                }
                _ => {}
            }
        }

        progress.mark(Step::Tray);
        // 3. Handle Tray actions
        let mut change_caffeine = caffeine.expired(Instant::now()).then_some(None);
        let mut next_language = None;
        let mut select_display = None;
        if let Some(pending) = &installing {
            let result = match pending.result.try_recv() {
                Ok(result) => Some(result),
                Err(crossbeam_channel::TryRecvError::Empty) => None,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    Some(Err(anyhow::anyhow!("Update worker stopped")))
                }
            };
            if let Some(result) = result {
                installing = None;
                match result {
                    Ok(update) => {
                        installed_update = Some(update);
                        if !editing_palette { note_input.pull(&mut notes); }
                        break 'main_loop;
                    }
                    Err(error) => {
                        tracing::warn!("Install update failed: {error:#}");
                        if !is_parked {
                            update_banner.dismiss(UPDATE_NOTICE_ID);
                            messages.push(ToastState {
                                error: true, title: ToastText::Key("update_install_failed"),
                                body: ToastText::Key("update_open_releases"), remaining_sec: 7.,
                            });
                            dirty = true;
                        }
                    }
                }
            }
        }

        if let Some((tag, pending)) = &staging_update {
            match pending.try_recv() {
                Ok(result) => {
                    let advertise = !is_parked && offer_update(
                        false, tag, config.skipped_update.as_deref(), deferred_update.as_deref(),
                    );
                    staging_update = None;
                    match result {
                        Ok(()) if advertise => {
                            update_banner.push(Notice::pillfer_update(UpdateNotice::Staged, String::new()));
                            dirty = true;
                        }
                        Ok(()) => {}
                        Err(error) => tracing::warn!("Could not download update in background: {error:#}"),
                    }
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => staging_update = None,
                Err(crossbeam_channel::TryRecvError::Empty) => {}
            }
        }

        for (manual, result) in updates.results.try_iter() {
            let notice = match result {
                Ok(Some(update)) => {
                    if !offer_update(manual, update.tag(), config.skipped_update.as_deref(), deferred_update.as_deref()) {
                        continue;
                    }
                    if config.download_updates_in_background && staging_update.is_none() && !manual {
                        staging_update = Some((update.tag().to_owned(), updates.stage(update.clone())));
                    }
                    let body = update.notes.lines().map(str::trim)
                        .find(|line| !line.is_empty() && !line.starts_with('#'))
                        .unwrap_or_default()
                        .trim_start_matches(['-', '*', ' ']).chars().take(140).collect::<String>();
                    let notice = Notice::pillfer_update(UpdateNotice::Available(update.tag().to_owned()), body);
                    available_update = Some(update);
                    notice
                }
                Ok(None) => {
                    available_update = None;
                    if !manual { continue; }
                    Notice::pillfer_update(UpdateNotice::Current, String::new())
                }
                Err(error) => {
                    tracing::warn!("Update check failed: {error}");
                    if !manual { continue; }
                    update_banner.dismiss(UPDATE_NOTICE_ID);
                    messages.push(ToastState {
                        error: true, title: "Pillfer".into(),
                        body: ToastText::Key("update_check_failed"), remaining_sec: 4.,
                    });
                    continue;
                }
            };
            update_banner.push(notice);
            dirty = true;
        }

        let mut popup_action = tray.handle_popup(&config, &locale, available_update.is_some(), &displays);
        while let Some(action) = popup_action.take().or_else(|| tray.poll_action()) {
            dirty = true;
            match action {
                TrayAction::OpenPalette => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Palette;
                    palette.reopen(&palette_index, &locale);
                    bridge.pending_keys.clear();
                    request_note_focus = true;
                    bridge.return_focus.activate(hwnd);
                }
                TrayAction::OpenNotes => bridge.pending_hotkeys.push(HOTKEY_NOTES_ID),
                TrayAction::OpenCamera => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Camera;
                    if booth.view.phase == island_core::booth::Phase::Off { copy_feedback = None; booth.enter(); }
                }
                TrayAction::Theme(theme) => {
                    config.apply_theme(theme);
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::TriggerOcr => {
                    spawn_region_picker(ocr_tx.clone());
                }
                TrayAction::Language(code) => next_language = Some(code),
                TrayAction::Shape(value) => {
                    config.shape_mode = value;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::Material(value) => {
                    config.material_mode = value;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::ToggleVinyl => {
                    config.vinyl_artwork = !config.vinyl_artwork;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::LiveCapture(value) => {
                    config.live_backdrop_capture = value;
                    renderer.set_live_capture(config.live_backdrop_capture);
                    dirty = true;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::ToggleAutoHide => {
                    config.auto_hide_when_idle = !config.auto_hide_when_idle;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::ToggleTabDodge => {
                    config.cursor_yield = !config.cursor_yield;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::ToggleFullscreenHide => {
                    config.hide_in_fullscreen = !config.hide_in_fullscreen;
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::FollowMouse | TrayAction::PinMonitor(_) => {
                    if let TrayAction::PinMonitor(i) = action {
                        let Some(display) = displays.get(i) else { continue };
                        config.preferred_monitor.clone_from(&display.name);
                        config.follow_mouse_monitor = false;
                    } else {
                        config.follow_mouse_monitor = !config.follow_mouse_monitor;
                    }
                    follow = monitors::Follow::default();
                    select_display = Some(monitors::initial(&displays, &config));
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::Caffeine(value) => change_caffeine = Some(value),
                TrayAction::ToggleNotesHotkey | TrayAction::ToggleMicHotkey | TrayAction::TogglePinHotkey => {
                    let (id, key, option) = if action == TrayAction::ToggleNotesHotkey {
                        (HOTKEY_NOTES_ID, b'N', &mut config.notes_hotkey)
                    } else if action == TrayAction::ToggleMicHotkey {
                        (HOTKEY_MIC_ID, b'M', &mut config.mic_hotkey)
                    } else {
                        (HOTKEY_PIN_ID, b'T', &mut config.pin_hotkey)
                    };
                    if set_shortcut(hwnd, id, key, !*option) {
                        *option = !*option;
                        let _ = config.save();
                    } else {
                        messages.push(ToastState {
                            error: true,
                            title: ToastText::Key("key_unavailable"),
                            body: format!("Ctrl+Shift+{}", key as char).into(),
                            remaining_sec: 3.0,
                        });
                    }
                    let _ = tray.rebuild(&config, &locale, &displays);
                }
                TrayAction::ToggleNotifications => {
                    if subscription.is_some() || config.live_notifications {
                        subscription = None;
                        start_listener = None;
                        banner = Banner::default();
                        config.live_notifications = false;
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    } else {
                        start_listener = Some(true);
                    }
                }
                TrayAction::ToggleStartup => {
                    toggle_startup(&mut tray, config.run_at_startup);
                }
                TrayAction::DemoSplit => {
                    if !config.agent_enabled { continue; }
                    agents.demo_split_active = !agents.demo_split_active;
                    if mode == IslandMode::Expanded {
                        mode = IslandMode::Compact;
                    }
                }
                TrayAction::DemoPermission => {
                    if !config.agent_enabled { continue; }
                    agents.pending_permission = Some(PendingPermission {
                        request_id: "demo-perm".into(),
                        agent: AgentKind::ClaudeCode,
                        tool_name: "Bash".into(),
                        summary: "cargo test --workspace (demo)".into(),
                    });
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Agents;
                }
                TrayAction::CheckUpdates => updates.check_now(),
                TrayAction::InstallUpdate => request_update = true,
                TrayAction::OpenReleases => {
                    let page = available_update.as_ref().map_or_else(
                        || island_providers::updater::RELEASES_PAGE.to_owned(),
                        |update| update.page(),
                    );
                    launches.open(page);
                }
                TrayAction::OpenConfig => {
                    let _ = config.save();
                    launches.open(Config::config_path().to_string_lossy().into_owned());
                }
                TrayAction::Quit => {
                    if installing.is_none() {
                        break 'main_loop;
                    }
                    if !is_parked {
                        update_banner.push(Notice::pillfer_update(UpdateNotice::Downloading, String::new()));
                        dirty = true;
                    }
                }
            }
        }

        let mut access_error = None;
        if let Some(request) = start_listener.take() {
            match Subscription::start(&config, request) {
                Ok(handle) => subscription = Some(handle),
                Err(_) => access_error = Some("notice_package"),
            }
        }
        if let Some(sub) = &subscription {
            for update in sub.events.try_iter() {
                dirty = true;
                match update {
                    Update::Ready => {
                        if !config.live_notifications {
                            config.live_notifications = true;
                            let _ = config.save();
                            tray.sync_labels(&config, &displays);
                        }
                    }
                    Update::Denied => access_error = Some("notice_permission"),
                    Update::Unavailable => access_error = Some("notice_package"),
                    Update::Show(notice) if !is_parked && notice.id != PHOTO_NOTICE_ID => banner.push(notice),
                    Update::Show(_) => {}
                    Update::Removed(id) => { if id != PHOTO_NOTICE_ID { banner.dismiss(id); } }
                }
            }
        }
        if let Some(key) = access_error {
            subscription = None;
            banner = Banner::default();
            config.live_notifications = false;
            let _ = config.save();
            tray.sync_labels(&config, &displays);
            messages.push(ToastState {
                error: true,
                title: ToastText::Key("notices"),
                body: ToastText::Key(key),
                remaining_sec: 7.0,
            });
        }

        progress.mark(Step::Displays);
        // A display change invalidates the previous HMONITOR handles and menu indices.
        let refresh = std::mem::take(&mut bridge.pending_reposition);
        if refresh {
            if let Ok(updated) = monitors::enumerate() {
                tray.rebuild(&config, &locale, &updated)?;
                displays = updated;
                select_display = Some(monitors::initial(&displays, &config));
                follow = monitors::Follow::default();
            }
        } else if select_display.is_none() && config.follow_mouse_monitor && displays.len() > 1 {
            // Keep the current hit target stable while dragging inside the island.
            let target = if bridge.mouse_down || active_drag_zone.is_some() { None } else { monitors::cursor(&displays) };
            select_display = follow.poll(current_display, target, Instant::now());
        }
        let mut repositioned = false;
        if let Some(index) = select_display {
            let display = &displays[index];
            let moved = mon_rect != display.rect;
            current_display = index;
            if moved || refresh {
                repositioned = true;
                // Pending coordinates and the captured track belong to the old DPI.
                active_drag_zone = None;
                pressed_zone = None;
                bridge.press_origin = None;
                bridge.pending_clicks.clear();
                bridge.pending_drag_pos = None;
                bridge.pending_wheel.clear();
                bridge.mouse_down = false;
                wheel = Wheel::default();
                edge_hover = Default::default();
                edge_brightness.leave();
                brightness = BrightnessState::default();
                brightness_reply = None;
                mon_rect = display.rect;
                let predicted = display.scale();
                position_stage(hwnd, display, predicted)?;
                // After crossing a DPI boundary the window has its final effective DPI.
                let dpi = window_scale(hwnd, predicted);
                if dpi != predicted {
                    position_stage(hwnd, display, dpi)?;
                }
                let (sl, st) = display.origin(STAGE_W, dpi);
                bridge.stage_left = sl;
                bridge.stage_top = st;
                bridge.dpi_scale = dpi;
                renderer.update_stage_screen_rect(
                    sl,
                    st,
                    dpi,
                    [mon_rect.right - mon_rect.left, mon_rect.bottom - mon_rect.top],
                );
                dirty = true;
                if moved {
                    bridge.hovered = false;
                    sp_drop = Spring::new(0.0, 290.0, 18.5);
                    last_fg_check = None;
                    fullscreen.invalidate();
                }
            }
        }

        if mode != IslandMode::Expanded || tab != ExpandedTab::AudioMixer || dismiss
            || is_parked || interrupted || drop_ready || refresh || repositioned
        {
            key_adjustments.clear();
        }
        if !pin_moves.is_empty() && !dismiss && mode == IslandMode::Expanded
            && tab == ExpandedTab::System && settings == SettingsPage::Pins
            && hardware.is_none() && !is_parked && !interrupted && !drop_ready && !repositioned
        {
            dirty |= edit_quick_tools(&mut config, pin_moves, &mut messages);
        }
        // The snapshot mailbox can reorder the newest session and master
        // readings. Only reconcile rows once both have been consumed.
        if let Some((route, snapshot)) = refreshed_sessions
            && reconcile_sessions(&mut audio, audio_route, route, snapshot,
                active_drag_zone.filter(|_| presented_route == audio_route))
        {
            outputs.refresh_apps(audio.sessions.len());
            dirty |= mode == IslandMode::Expanded && tab == ExpandedTab::AudioMixer;
        }
        let can_adjust = audio_control_ready(audio_route, presented_route, outputs.switching);
        let scrolls = bridge.pending_wheel.drain(..).map(|(point, delta)| {
            let target = if mode != IslandMode::Expanded && edges_enabled {
                edge_wheel(edge_hover.wheel_edge(&bridge.layout, point))
            } else {
                wheel_target(mode, tab, tools_sub, &hit_zones, point)
            };
            (target, delta, false)
        });
        for (target, delta, keyboard) in scrolls.chain(key_adjustments.into_iter().map(|(t, d)| (t, d, true))) {
            if active_drag_zone.is_some() || bridge.mouse_down
                || (!can_adjust && matches!(target, WheelTarget::Master | WheelTarget::App(_))) {
                wheel = Wheel::default();
                continue;
            }
            let steps = if keyboard {
                wheel = Wheel::default();
                i32::from(delta)
            } else {
                wheel.steps(target, delta)
            };
            if steps == 0 { continue; }
            match target {
                WheelTarget::Tool(tool) => match tool {
                    ToolsSubTab::Notes => notes.page.advance(-steps, notes.rows.len()),
                    ToolsSubTab::Shelf => shelf_page.advance(-steps, shelf.items.len()),
                    ToolsSubTab::Clips => clips_page.advance(-steps, clips.len()),
                    ToolsSubTab::Palette => palette.move_selection(-(steps as isize)),
                    ToolsSubTab::Focus | ToolsSubTab::Camera => {}
                },
                WheelTarget::Master => {
                    audio.master_volume = (audio.master_volume + steps as f32 * 0.05).clamp(0., 1.);
                    let _ = cmd_tx.send(IslandCommand::SetMasterVolume { route: audio_route, volume: audio.master_volume });
                    if edge_hover.target() != Some(Edge::Volume) {
                        last_vol_hud_at = Some(Instant::now());
                    }
                }
                WheelTarget::App(pid) => {
                    if let Some(app) = audio.sessions.iter_mut().find(|app| app.pid == pid) {
                        app.volume = (app.volume + steps as f32 * 0.05).clamp(0., 1.);
                        let _ = cmd_tx.send(IslandCommand::SetAppVolume { route: audio_route, pid, volume: app.volume });
                    }
                }
                WheelTarget::Brightness if mode != IslandMode::Expanded && !edge_brightness.ready() => {
                    if edge_brightness.start() {
                        let _ = cmd_tx.send(edge_brightness.refresh(displays[current_display].brightness_target(displays.len() == 1)));
                    }
                    edge_brightness.queue(steps);
                }
                WheelTarget::Brightness if brightness.supported => {
                    let level = (i32::from(brightness.level) + steps * 5).clamp(0, 100) as u8;
                    if let Some(cmd) = request_brightness(&mut brightness, &mut brightness_revision, level) {
                        let _ = cmd_tx.send(cmd);
                    }
                }
                _ => {}
            }
        }

        progress.mark(Step::Controls);
        if note_anchor.is_some() && !bridge.selecting_text && bridge.pending_clicks.is_empty() {
            note_anchor = None;
            pressed_zone = None;
        }
        // 6. Handle live slider drag-scrubbing and Clicks on HitZones
        if let Some((x, y)) = bridge.press_origin.take() {
            let origin = hit_zones.iter().rev().find(|z| z.contains(x, y)).copied();
            pressed_zone = origin.map(|z| z.id);
            // A shortcut can turn into an unrelated button or slider while
            // the second press of a double-click is already on its way.
            suppress_release = false;
            if let Some((when, point, previous)) = transition_click.take()
                && pressed_zone.is_some_and(|next| changed_click_action(previous, next))
            {
                use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
                use windows::Win32::UI::WindowsAndMessaging::{
                    GetSystemMetrics, SM_CXDOUBLECLK, SM_CYDOUBLECLK,
                };
                let (delay, bounds) = unsafe {
                    (GetDoubleClickTime(), [GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK)])
                };
                if repeated_click(Instant::now().saturating_duration_since(when),
                    point, [x, y], bridge.dpi_scale, delay, bounds)
                {
                    suppress_release = true;
                    pressed_zone = None;
                }
            }
            active_drag_zone = origin.filter(|_| !suppress_release).and_then(SliderDrag::begin);
            note_anchor = None;
            if pressed_zone == Some(HitZoneId::NoteInput) && note_input.active {
                note_input.focus();
                let at = renderer.note_position(x);
                note_input.select(at, at, if editing_palette { &mut palette.query } else { &mut notes });
                note_anchor = Some(at);
            }
            shelf_drag = pressed_zone.and_then(|pressed| {
                if let HitZoneId::ShelfRow(id) = pressed { Some((id, x, y)) } else { None }
            });
        }
        // A no-activate overlay may lose WM_MOUSEMOVE as soon as the pointer
        // crosses its transparent edge. Only track presses originating on a row.
        if let (Some((id, x, y)), Some(reg)) = (shelf_drag, &registration) {
            let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
            let mut pt = POINT::default();
            let cursor = if down && unsafe { GetCursorPos(&mut pt) }.is_ok() {
                Some(bridge.screen_to_stage([pt.x, pt.y]))
            } else { None };
            let pending_release = !bridge.pending_clicks.is_empty();
            if start_shelf_export([x, y], cursor, pending_release) {
                shelf_drag = None;
                pressed_zone = None;
                bridge.mouse_down = false;
                bridge.pending_drag_pos = None;
                let paths = shelf.paths_for(id);
                if !paths.is_empty() {
                    if let Err(err) = reg.export(&paths) {
                        tracing::warn!("File drag failed: {err}");
                    }
                }
                // OLE dispatches window messages while it owns the gesture.
                bridge.pending_clicks.clear();
                continue;
            }
            if !down || pending_release {
                shelf_drag = None;
                bridge.mouse_down = false;
                if !pending_release { pressed_zone = None; }
            }
        } else if !bridge.mouse_down {
            shelf_drag = None;
        }
        if let Some(anchor) = note_anchor {
            if let Some((x, _)) = bridge.pending_drag_pos.take() {
                note_input.select(anchor, renderer.note_position(x), if editing_palette { &mut palette.query } else { &mut notes });
            }
        }
        let motion = bridge.pending_drag_pos.take();
        if let Some(drag) = active_drag_zone.as_mut() {
            // This overlay is not activated by the press, so Win32 capture
            // alone cannot guarantee moves or button-up outside its boundary.
            let release = bridge.pending_clicks.first().copied();
            let held = release.is_none() && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
            let mut pt = POINT::default();
            let cursor = if release.is_none() && unsafe { GetCursorPos(&mut pt) }.is_ok() {
                Some(bridge.screen_to_stage([pt.x, pt.y])[0])
            } else { None };
            let id = drag.zone.id;
            let valid = !bridge.session.inactive() && !is_parked && !drop_ready
                && mode == IslandMode::Expanded && drag.available(tab, settings == SettingsPage::Appearance, &audio)
                && (id != HitZoneId::BrightnessBar || brightness.supported)
                && (can_adjust || !matches!(id, HitZoneId::MasterVolumeBar | HitZoneId::AppVolumeBar(_)));
            let sample = if valid { drag.sample(release, cursor, motion) } else { None };
            if let Some(frac) = sample {
                match id {
                    HitZoneId::WidthBar => config.compact_extra_width = (frac * 80.).round() as u8,
                    HitZoneId::RefractionBar => config.glass_refraction_strength = frac * 2.5,
                    HitZoneId::MediaSeekBar => {
                        let _ = cmd_tx.send(IslandCommand::MediaSeekMs((media.duration_ms as f32 * frac) as i64));
                    }
                    HitZoneId::MasterVolumeBar => {
                        audio.master_volume = frac;
                        let _ = cmd_tx.send(IslandCommand::SetMasterVolume { route: audio_route, volume: frac });
                    }
                    HitZoneId::BrightnessBar => {
                        let lvl = (frac * 100.0).round() as u8;
                        if let Some(cmd) = request_brightness(&mut brightness, &mut brightness_revision, lvl) {
                            let _ = cmd_tx.send(cmd);
                        }
                    }
                    HitZoneId::AppVolumeBar(pid) => {
                        if let Some(s) = audio.sessions.iter_mut().find(|s| s.pid == pid) {
                            s.volume = frac;
                            let _ = cmd_tx.send(IslandCommand::SetAppVolume { route: audio_route, pid, volume: frac });
                        }
                    }
                    _ => {}
                }
            }
            if release.is_some() {
                bridge.pending_clicks.remove(0);
            }
            bridge.mouse_down = held && valid;
            if !bridge.mouse_down {
                if sample.is_none() && let Some(command) = drag.master_readback(audio_route, can_adjust) {
                    let _ = cmd_tx.send(command);
                }
                if matches!(id, HitZoneId::WidthBar | HitZoneId::RefractionBar) {
                    let _ = config.save();
                }
                pressed_zone = None;
                active_drag_zone = None;
            }
        }

        let mut requested_tool = None;
        let mut mouse_opened_panel = false;
        if dismiss {
            keyboard_button = None;
            if sharing.is_some() || share_pending.is_some() {
                sharing = None;
                share_pending = None;
                navigation.0 = (tools_sub == ToolsSubTab::Shelf).then_some(HitZoneId::ShelfQr);
            } else if tab == ExpandedTab::System && (settings != SettingsPage::Home || hardware.is_some()) {
                navigation.0 = Some(if hardware.take().is_some() { HitZoneId::Hardware }
                    else { HitZoneId::Settings(settings) });
                settings = SettingsPage::Home;
                shortcut_error = false;
            } else {
                mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
        }
        let mut clicks: Vec<_> = bridge.pending_clicks.drain(..).map(|(x,y)| (x,y,None)).collect();
        if let Some(zone) = keyboard_button.filter(|_| clicks.is_empty() && !drop_ready
            && !bridge.session.inactive() && mode == IslandMode::Expanded)
        {
            clicks.push(((zone.left + zone.right) * 0.5, (zone.top + zone.bottom) * 0.5, Some(zone)));
            if matches!(zone.id, HitZoneId::NoteInput | HitZoneId::ToolsSubNotes) {
                navigation.0 = None;
            }
            request_note_focus = true;
        }
        for (cx, cy, key_zone) in clicks {
            if key_zone.is_none() && std::mem::take(&mut suppress_release) {
                continue;
            }
            let pressed = key_zone.map(|z| z.id).or_else(|| pressed_zone.take());
            if let Some(anchor) = note_anchor.take() {
                note_input.select(anchor, renderer.note_position(cx), if editing_palette { &mut palette.query } else { &mut notes });
                continue;
            }
            let hit = key_zone.or_else(|| hit_zones
                .iter()
                .rev()
                .find(|z| z.contains(cx, cy))
                .copied());
            if let Some(zone) = hit {
                if !accept_release(pressed, zone.id) {
                    continue;
                }
                if key_zone.is_none() && matches!(zone.id,
                    HitZoneId::Quick(_) | HitZoneId::CameraRecover | HitZoneId::CameraStart | HitZoneId::CameraShutter
                    | HitZoneId::CameraSave | HitZoneId::CameraOpen | HitZoneId::CameraCopy)
                {
                    transition_click = Some((Instant::now(), [cx, cy], zone.id));
                }
                match zone.id {
                    HitZoneId::DismissNotification(id) => {
                        if id == UPDATE_NOTICE_ID { update_banner.dismiss(id); } else { banner.dismiss(id); }
                        dirty = true;
                    }
                    HitZoneId::OpenNotification(id) => {
                        let source = if id == UPDATE_NOTICE_ID { &mut update_banner } else { &mut banner };
                        if let Some(notice) = source.dismiss(id) {
                            if notice.is_pillfer_update() {
                                mouse_opened_panel |= key_zone.is_none() && mode != IslandMode::Expanded;
                                mode = IslandMode::Expanded;
                                tab = ExpandedTab::System;
                                settings = SettingsPage::Home;
                                hardware = None;
                            } else if notice.is_saved_photo() {
                                if let Some(photo) = booth.hidden_photo() {
                                    launches.start(Target::Photo(photo.clone()));
                                }
                            } else if let Some(url) = notice.meeting_url {
                                launches.open(url);
                            } else if !notice.app_id.is_empty() {
                                launches.start(Target::Notification { app: notice.app, id: notice.app_id });
                            }
                        }
                    }
                    HitZoneId::IslandBody => {
                        if mode != IslandMode::Expanded {
                            mouse_opened_panel |= key_zone.is_none();
                            mode = IslandMode::Expanded;
                            if config.agent_enabled && agents.pending_permission.is_some() {
                                tab = ExpandedTab::Agents;
                            }
                        }
                    }
                    HitZoneId::CollapseButton => {
                        mode = IslandMode::Compact;
                    }
                    HitZoneId::TabMedia => tab = ExpandedTab::Media,
                    HitZoneId::TabTools => tab = ExpandedTab::Tools,
                    HitZoneId::TabMixer => tab = ExpandedTab::AudioMixer,
                    HitZoneId::TabAgents => { if config.agent_enabled { tab = ExpandedTab::Agents; } }
                    HitZoneId::TabSystem => {
                        tab = ExpandedTab::System;
                        settings = SettingsPage::Home;
                        hardware = None;
                    }
                    HitZoneId::ToolsPage(delta) => match tools_sub {
                        ToolsSubTab::Notes => notes.page.advance(delta, notes.rows.len()),
                        ToolsSubTab::Shelf => shelf_page.advance(delta, shelf.items.len()),
                        ToolsSubTab::Clips => clips_page.advance(delta, clips.len()),
                        _ => {}
                    },
                    HitZoneId::NoteInput if editing_palette => note_input.focus(),
                    HitZoneId::ToolsSubNotes | HitZoneId::NoteInput => {
                        mode = IslandMode::Expanded;
                        tab = ExpandedTab::Tools;
                        tools_sub = ToolsSubTab::Notes;
                        unsafe { let _ = SetForegroundWindow(hwnd); }
                    }
                    HitZoneId::NoteType => notes.todo = !notes.todo,
                    HitZoneId::NoteSave => notes.commit(),
                    HitZoneId::NoteEdit(i) => {
                        notes.edit(i);
                        unsafe { let _ = SetForegroundWindow(hwnd); }
                    }
                    HitZoneId::NoteCheck(i) => notes.check(i),
                    HitZoneId::NotePin(i) => notes.pin(i),
                    HitZoneId::NoteCopy(i) => {
                        if let Some(row) = notes.rows.get(i) {
                            let _ = cmd_tx.send(IslandCommand::CopyText(row.text.clone()));
                        }
                    }
                    HitZoneId::NoteDelete(i) => {
                        if pressed == Some(zone.id) { notes.remove(i); }
                    }
                    HitZoneId::NoteUndo => notes.undo(),
                    HitZoneId::ToolsSubShelf => {
                        mode = IslandMode::Expanded;
                        tab = ExpandedTab::Tools;
                        tools_sub = ToolsSubTab::Shelf;
                    }
                    HitZoneId::ToolsCamera => {
                        tools_sub = ToolsSubTab::Camera;
                        if booth.view.phase == island_core::booth::Phase::Off { copy_feedback = None; booth.enter(); }
                    }
                    HitZoneId::CameraPermissions => launches.open("ms-settings:privacy-webcam"),
                    HitZoneId::CameraStart => { copy_feedback = None; booth.open(); }
                    HitZoneId::CameraRecover => booth.recover(),
                    HitZoneId::CameraShutter => booth.shoot(),
                    HitZoneId::CameraFilter(i) => booth.choose(i),
                    HitZoneId::CameraSave => {
                        copy_feedback = None;
                        booth.save();
                    }
                    HitZoneId::CameraCopyImage => booth.copy(&cmd_tx, false),
                    HitZoneId::CameraCopy => booth.copy(&cmd_tx, true),
                    HitZoneId::CameraOpen => {
                        if let Some(path) = booth.saved_photo() {
                            launches.start(Target::Photo(path.to_owned()));
                        }
                    }
                    HitZoneId::ToolsSubClips => tools_sub = ToolsSubTab::Clips,
                    HitZoneId::ToolsSubFocus => tools_sub = ToolsSubTab::Focus,
                    HitZoneId::TriggerOcr => {
                        mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
                        spawn_region_picker(ocr_tx.clone());
                    }
                    HitZoneId::OpenClocks => {
                        mode = IslandMode::Expanded;
                        tab = ExpandedTab::Tools;
                        tools_sub = ToolsSubTab::Focus;
                    }
                    HitZoneId::WatchToggle => stopwatch.toggle(Instant::now()),
                    HitZoneId::WatchReset => stopwatch.reset(),
                    HitZoneId::PomodoroAdjust(delta) => {
                        if let Some(mins) = pomodoro.adjust_minutes(delta) {
                            config.pomodoro_minutes = mins;
                            let _ = config.save();
                        }
                    }
                    HitZoneId::PomodoroToggle => pomodoro.toggle(),
                    HitZoneId::PomodoroReset => pomodoro.reset(),
                    HitZoneId::PomodoroPreset(mins) => {
                        pomodoro.set_minutes(mins);
                        config.pomodoro_minutes = mins;
                        let _ = config.save();
                    }
                    HitZoneId::ShelfAddFile => {
                        spawn_file_picker(file_pick_tx.clone());
                    }
                    HitZoneId::ShelfRow(id) => shelf.toggle(id),
                    HitZoneId::ShelfRemember => {
                        config.remember_shelf = !config.remember_shelf;
                        let _ = config.save();
                        shelf_changed = true;
                    }
                    HitZoneId::ShelfCopyFile(id) => {
                        let _ = cmd_tx.send(IslandCommand::CopyFiles(shelf.paths_for(id)));
                    }
                    HitZoneId::ShelfOpen(id) => {
                        if let Some(item) = shelf.items.iter().find(|s| s.id == id) {
                            launches.open(item.path.clone());
                        }
                    }
                    HitZoneId::ShelfCopyPaths => {
                        if let Some(text) = shelf.selected_path_text() {
                            let _ = cmd_tx.send(IslandCommand::CopyText(text));
                        }
                    }
                    HitZoneId::ShelfOpenFolder => {
                        if let Some(folder) = shelf.selected_parent_folder() {
                            launches.start(Target::Folder(folder));
                        }
                    }
                    HitZoneId::ShelfImage(action) => {
                        if !image_busy && let Some(path) = island_core::shelf::selected_image(&shelf.items, &shelf.selected) {
                            image_busy = cmd_tx.send(IslandCommand::ExportImage(path.to_owned(), action)).is_ok();
                            dirty = true;
                        }
                    }
                    HitZoneId::ShelfZip => {
                        if !shelf_zip_busy {
                            let paths = shelf.selected_paths();
                            if !paths.is_empty() {
                                shelf_zip_busy = cmd_tx.send(IslandCommand::ZipShelfFiles(paths)).is_ok();
                                dirty = true;
                            }
                        }
                    }
                    HitZoneId::ShelfRemove(id) => {
                        if let Some(item) = shelf.items.iter().find(|s| s.id == id) {
                            imports.remove(&item.path);
                        }
                        shelf.items.retain(|s| s.id != id);
                        shelf.selected.retain(|v| *v != id);
                        shelf_changed = true;
                        shelf_page.advance(0, shelf.items.len());
                    }
                    HitZoneId::ShelfClear => {
                        imports.clear();
                        shelf.items.clear();
                        shelf.selected.clear();
                        shelf_changed = true;
                        shelf_page = ToolPage::default();
                    }
                    HitZoneId::CloseQr => {
                        sharing = None;
                        share_pending = None;
                        if key_zone.is_some() && tools_sub == ToolsSubTab::Shelf {
                            navigation.0 = Some(HitZoneId::ShelfQr);
                        }
                    }
                    HitZoneId::ShelfQr => {
                        if let [path] = shelf.selected_paths().as_slice() {
                            share_pending = Some(share::prepare(true, path.clone()));
                        }
                    }
                    HitZoneId::ClipQr(id) => {
                        if let Some(clip) = clips.iter().find(|clip| clip.id == id && clip.image.is_none()) {
                            share_pending = Some(share::prepare(false, clip.full_text.clone()));
                        }
                    }
                    HitZoneId::ClipCopy(id) => {
                        if let Some(c) = clips.iter().find(|c| c.id == id) {
                            let _ = cmd_tx.send(match &c.image {
                                Some(image) => IslandCommand::CopyImage(image.clone()),
                                None => IslandCommand::CopyText(c.full_text.clone()),
                            });
                        }
                    }
                    HitZoneId::PaletteItem(idx) => {
                        if let Some(entry) = palette.results.get(idx).cloned() {
                            bridge.pending_keys.clear();
                            execute_palette_action(
                                entry.action,
                                &mut launches,
                                &cmd_tx,
                                &mut config,
                                &tray, &displays,
                                &mut mode,
                                &mut tab,
                                &mut tools_sub,
                                &mut palette, &locale, &mut requested_tool,
                                &mut pomodoro,
                                &media,
                                &ocr_tx,
                            );
                        }
                    }
                    // Slider actions are resolved once, against the original press.
                    HitZoneId::BrightnessBar | HitZoneId::MasterVolumeBar | HitZoneId::AppVolumeBar(_)
                    | HitZoneId::MediaSeekBar | HitZoneId::WidthBar | HitZoneId::RefractionBar => {}
                    HitZoneId::MediaPrev => {
                        let _ = cmd_tx.send(IslandCommand::MediaPrev);
                    }
                    HitZoneId::MediaToggle => {
                        let _ = cmd_tx.send(IslandCommand::MediaToggle);
                    }
                    HitZoneId::MediaNext => {
                        let _ = cmd_tx.send(IslandCommand::MediaNext);
                    }
                    HitZoneId::NextOutputs => outputs.next_page(),
                    HitZoneId::NextAudioApps => outputs.next_apps(audio.sessions.len()),
                    HitZoneId::ChooseOutput(index, revision) => {
                        if let Some(id) = outputs.resolve(index, revision).map(|device| device.id.clone()) {
                            outputs.feedback = None;
                            outputs.switching = cmd_tx.send(IslandCommand::SetAudioOutput(id)).is_ok();
                        }
                    }
                    HitZoneId::MicMute(state) => {
                        if pressed != Some(zone.id) { continue; }
                        if let Some(muted) = state {
                            let _ = cmd_tx.send(IslandCommand::SetMicMuted(!muted));
                        } else {
                            messages.push(ToastState {
                                error: true,
                                title: ToastText::Key("mic_error"),
                                body: ToastText::Key("default_mic"),
                                remaining_sec: 2.0,
                            });
                        }
                    }
                    HitZoneId::Caffeine => {
                        if pressed != Some(zone.id) { continue; }
                        change_caffeine = Some(caffeine.minutes().is_none().then_some(0));
                    }
                    HitZoneId::CaffeineDuration(min) => {
                        if pressed != Some(zone.id) { continue; }
                        change_caffeine = Some(Some(min));
                    }
                    HitZoneId::AppMute(pid) => {
                        if can_adjust && !outputs.switching {
                            if let Some(app) = audio.sessions.iter().find(|app| app.pid == pid) {
                                let _ = cmd_tx.send(IslandCommand::SetAppMute {
                                    route: audio_route, pid, muted: !app.muted,
                                });
                            }
                        }
                    }
                    HitZoneId::MasterMute => {
                        if can_adjust && !outputs.switching {
                            let _ = cmd_tx.send(IslandCommand::ToggleMasterMute { route: audio_route });
                        }
                    }
                    HitZoneId::PermissionAllow => {
                        if let Some(perm) = agents.pending_permission.take() {
                            let _ = cmd_tx.send(IslandCommand::AnswerPermission {
                                request_id: perm.request_id,
                                allow: true,
                            });
                        }
                    }
                    HitZoneId::PermissionDeny => {
                        if let Some(perm) = agents.pending_permission.take() {
                            let _ = cmd_tx.send(IslandCommand::AnswerPermission {
                                request_id: perm.request_id,
                                allow: false,
                            });
                        }
                    }
                    HitZoneId::ToggleShape => {
                        config.shape_mode = match config.shape_mode {
                            ShapeMode::FloatingPill => ShapeMode::MacBookNotch,
                            ShapeMode::MacBookNotch => ShapeMode::FloatingPill,
                        };
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::ToggleMaterial => {
                        config.material_mode = match config.material_mode {
                            MaterialMode::LiquidGlass => MaterialMode::Obsidian,
                            MaterialMode::Obsidian => MaterialMode::LiquidGlass,
                        };
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::ToggleLiveCapture => {
                        config.live_backdrop_capture = !config.live_backdrop_capture;
                        renderer.set_live_capture(config.live_backdrop_capture);
                        dirty = true;
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::ToggleAutoHide => {
                        config.auto_hide_when_idle = !config.auto_hide_when_idle;
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::ToggleVinyl => {
                        config.vinyl_artwork = !config.vinyl_artwork;
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::Quick(tool) => {
                        if config.quick_tools.contains(&tool) {
                            mouse_opened_panel |= key_zone.is_none() && mode != IslandMode::Expanded;
                            requested_tool = Some(tool);
                        }
                    }
                    HitZoneId::QuickPin(_) | HitZoneId::QuickDrag(_) => {
                        if settings != SettingsPage::Pins { continue; }
                        let (tool, delta) = match (pressed, zone.id) {
                            (Some(HitZoneId::QuickDrag(tool)), HitZoneId::QuickDrag(target)) => {
                                let index = |item| config.quick_tools.iter().position(|&t| t == item);
                                let (Some(from),Some(to)) = (index(tool),index(target)) else { continue };
                                if from == to { continue; }
                                (tool, to as i8 - from as i8)
                            }
                            (_, HitZoneId::QuickPin(tool)) => (tool, 0),
                            _ => continue,
                        };
                        dirty |= edit_quick_tools(&mut config, [(tool, delta)], &mut messages);
                    }
                    HitZoneId::Settings(page) => {
                        if key_zone.is_some() {
                            navigation.0 = Some(HitZoneId::Settings(if page == SettingsPage::Home {
                                settings
                            } else { SettingsPage::Home }));
                        }
                        settings = page;
                        shortcut_error = false;
                    }
                    HitZoneId::Theme(theme) => {
                        config.apply_theme(theme);
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::FollowCursor => {
                        config.follow_mouse_monitor = !config.follow_mouse_monitor;
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
                    }
                    HitZoneId::PaletteShortcut | HitZoneId::OcrShortcut => {
                        let palette_key = zone.id == HitZoneId::PaletteShortcut;
                        shortcut_error = !switch_shortcut(&mut config, palette_key,
                            |alt| register_action(hwnd, palette_key, alt),
                            |alt| unsafe { UnregisterHotKey(Some(hwnd), action_id(palette_key, alt)).is_ok() });
                        if !shortcut_error {
                            let _ = config.save();
                            let _ = tray.rebuild(&config, &locale, &displays);
                        }
                    }
                    HitZoneId::Hardware => {
                        drive_page = 0;
                        if hardware.take().is_none() {
                            hardware = Some(island_providers::hardware::Monitor::open());
                        }
                    }
                    HitZoneId::HardwareNext => drive_page = drive_page.wrapping_add(1),
                    HitZoneId::CycleLanguage => {
                        next_language = Some(match config.language.as_str() {
                            "auto" => "vi",
                            "vi" => "en",
                            _ => "auto",
                        });
                    }
                    HitZoneId::CheckUpdates => request_update = true,
                    choice @ (HitZoneId::DeferUpdate | HitZoneId::SkipUpdate) => {
                        if installing.is_none() && let Some(update) = available_update.take() {
                            deferred_update = Some(update.tag().to_owned());
                            if choice == HitZoneId::SkipUpdate {
                                config.skipped_update = Some(update.tag().to_owned());
                                if let Err(error) = config.save() {
                                    tracing::warn!("Could not save skipped update: {error}");
                                }
                            }
                            update_banner.dismiss(UPDATE_NOTICE_ID);
                            dirty = true;
                        }
                    }
                    HitZoneId::ToggleStartup => {
                        toggle_startup(&mut tray, config.run_at_startup);
                    }
                }
            }
        }

        // Resolve clicks against the list that was actually presented before hot-plug updates.
        if let Some(devices) = refreshed_outputs {
            outputs.update(devices);
        }
        if shelf_changed {
            shelf_changed = false;
            if persisted || config.remember_shelf {
                match shelf.persist(config.remember_shelf, imports.restoring()) {
                    Ok(()) => persisted = config.remember_shelf,
                    Err(err) => {
                        tracing::warn!("Saving file shelf failed: {err}");
                        config.remember_shelf = persisted;
                        let _ = config.save();
                    }
                }
            }
        }
        if let Some(minutes) = change_caffeine {
            dirty = true;
            let key = if !caffeine.set(minutes) {
                "awake_error"
            } else {
                match minutes {
                    None => "off",
                    Some(30) => "awake_30",
                    Some(60) => "awake_60",
                    Some(120) => "awake_120",
                    _ => "awake_until",
                }
            };
            tray.set_caffeine(caffeine.minutes());
            messages.push(ToastState {
                error: key == "awake_error",
                title: ToastText::Key("awake"),
                body: ToastText::Key(key),
                remaining_sec: 2.0,
            });
        }
        if let Some(code) = next_language {
            dirty = true;
            config.language = code.to_owned();
            locale = island_core::i18n::Locale::load(code, ui_language);
            toast_elapsed = 0.;
            palette_index.relocalize(&locale);
            palette.refresh(&palette_index, &locale);
            renderer.clear_text_cache();
            if let Err(err) = tray.rebuild(&config, &locale, &displays) {
                tracing::warn!("Tray language update failed: {err}");
            }
            let _ = config.save();
        }

        progress.mark(Step::Notes);
        // 6b. Only the active text tool receives keyboard events.
        bridge.keyboard_capture_active =
            mode == IslandMode::Expanded && tab == ExpandedTab::Tools && matches!(tools_sub, ToolsSubTab::Palette | ToolsSubTab::Notes);
        let keys: Vec<KeyAction> = bridge.pending_keys.drain(..).collect();
        for ka in keys {
            if !bridge.keyboard_capture_active || requested_tool.is_some() {
                break;
            }
            if tools_sub == ToolsSubTab::Notes {
                match ka {
                    KeyAction::Char(ch) => notes.insert(ch),
                    KeyAction::Backspace => notes.backspace(),
                    KeyAction::Delete => notes.delete_char(),
                    KeyAction::Left => notes.left(),
                    KeyAction::Right => notes.right(),
                    KeyAction::Up => notes.page.advance(-1, notes.rows.len()),
                    KeyAction::Down => notes.page.advance(1, notes.rows.len()),
                    KeyAction::Paste => {
                        if let Some(text) = island_providers::clipboard::paste_text() {
                            for ch in text.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
                                notes.insert(ch);
                                if notes.at_limit() { break; }
                            }
                        }
                    }
                    KeyAction::Enter => notes.commit(),
                    KeyAction::Escape if notes.editing.is_some() || !notes.draft.is_empty() => notes.cancel(),
                    KeyAction::Escape => mode = if media.active { IslandMode::Compact } else { IslandMode::Idle },
                }
                continue;
            }
            match ka {
                KeyAction::Left | KeyAction::Right | KeyAction::Delete => {}
                KeyAction::Paste => {
                    if let Some(text) = island_providers::clipboard::paste_text()
                        && crate::note_input::append_query(&mut palette.query, &text)
                    {
                        palette.refresh(&palette_index, &locale);
                    }
                }
                KeyAction::Char(ch) => {
                    if crate::note_input::append_query(&mut palette.query, ch.encode_utf8(&mut [0; 4])) {
                        palette.refresh(&palette_index, &locale);
                    }
                }
                KeyAction::Backspace => {
                    palette.query.pop();
                    palette.refresh(&palette_index, &locale);
                }
                KeyAction::Up => palette.move_selection(-1),
                KeyAction::Down => palette.move_selection(1),
                KeyAction::Enter => {
                    if let Some(entry) = palette.results.get(palette.selected).cloned() {
                        execute_palette_action(
                            entry.action,
                            &mut launches,
                            &cmd_tx,
                            &mut config,
                            &tray, &displays,
                            &mut mode,
                            &mut tab,
                            &mut tools_sub,
                            &mut palette, &locale, &mut requested_tool,
                            &mut pomodoro,
                            &media,
                            &ocr_tx,
                        );
                        break;
                    }
                }
                KeyAction::Escape => {
                    mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
                    break;
                }
            }
        }

        // Alt+Space and pinned buttons share the same transition. Pinning only
        // controls visibility on the hover bar, never access from search.
        if let Some(tool) = requested_tool.filter(|_| !drop_ready && !is_parked && !bridge.session.inactive()) {
            use island_core::quick::Tool;
            bridge.keyboard_capture_active = false;
            hardware = None;
            mode = IslandMode::Expanded;
            (tab, tools_sub, settings) = tool.destination(tools_sub);
            shortcut_error = false;
            match tool {
                Tool::Hardware => {
                    drive_page = 0;
                    hardware = Some(island_providers::hardware::Monitor::open());
                }
                Tool::Camera => {
                    copy_feedback = None;
                    booth.enter();
                }
                Tool::Clipboard => clips_page = ToolPage::default(),
                Tool::Audio | Tool::Focus | Tool::Settings => {}
            }
        }

        // 7. Collapse when clicking outside the Expanded island
        if mode == IslandMode::Expanded {
            let ldown = (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0;
            if ldown && !prev_lbutton_down {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                    let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
                    let lx = pt.x as f32 / bridge.dpi_scale;
                    let ly = pt.y as f32 / bridge.dpi_scale;
                    if sdf_island(lx, ly, &bridge.layout) > 4.0 {
                        mode = if media.active || agents.has_live_activity() {
                            IslandMode::Compact
                        } else {
                            IslandMode::Idle
                        };
                    }
                }
            }
            prev_lbutton_down = ldown;
        } else {
            prev_lbutton_down = false;
            mode = if media.active {
                IslandMode::Compact
            } else {
                IslandMode::Idle
            };
        }

        // Give the panel keyboard focus only after the opening click is accepted.
        if mouse_opened_panel && mode == IslandMode::Expanded && !is_parked && !bridge.session.inactive() {
            bridge.return_focus.activate(hwnd);
        }
        if mode != IslandMode::Expanded || tab != ExpandedTab::Tools || tools_sub != ToolsSubTab::Notes {
            if !notes.draft.is_empty() || notes.editing.is_some() { notes.commit(); }
        }
        if request_update && installing.is_none() {
            let status = if let Some(update) = available_update.clone() {
                installing = Some(updates.install(update));
                UpdateNotice::Downloading
            } else {
                updates.check_now();
                UpdateNotice::Checking
            };
            if !is_parked {
                update_banner.push(Notice::pillfer_update(status, String::new()));
                dirty = true;
            }
        }
        let next_percent = installing.as_ref().map(|pending| pending.percent());
        dirty |= tab == ExpandedTab::System && next_percent != download_percent;
        download_percent = next_percent;

        let notes_open = !bridge.session.inactive() && mode == IslandMode::Expanded && tab == ExpandedTab::Tools
            && tools_sub == ToolsSubTab::Notes;
        let palette_open = !bridge.session.inactive() && mode == IslandMode::Expanded
            && tab == ExpandedTab::Tools && tools_sub == ToolsSubTab::Palette;
        if !notes_open && !palette_open || editing_palette != palette_open {
            note_anchor = None;
            if bridge.selecting_text && unsafe { GetCapture() } == hwnd {
                unsafe { let _ = ReleaseCapture(); }
            }
        }
        if editing_palette != palette_open {
            note_input.sync(false, false, &notes);
            note_input.preview = None;
            editing_palette = palette_open;
        }
        let editor_open = notes_open || palette_open;
        bridge.keyboard_capture_active = editor_open;
        note_input.sync(editor_open, request_note_focus, if palette_open { &palette.query } else { &notes });
        if mode != IslandMode::Expanded {
            navigation.0 = None;
            bridge.return_focus.finish(hwnd);
        }
        let focused = editor_open && note_input.focused();
        dirty |= focused != note_focused;
        note_focused = focused;
        notes.flush();

        progress.mark(Step::Fullscreen);
        // 8. Fullscreen detector & Topmost upkeep
        let now = Instant::now();
        let fullscreen_hidden = fullscreen.poll(config.hide_in_fullscreen, now);
        let vol_hud_on = update_volume_hud(
            now, &mut last_vol_hud_at, &mut sp_vol_hud, fullscreen_hidden,
            interrupted || bridge.session.inactive(),
        );
        let volume_only = fullscreen_hidden && vol_hud_on;
        dirty |= volume_only != was_volume_only;
        was_volume_only = volume_only;
        {
            let should_park = bridge.session.park(fullscreen_hidden, vol_hud_on);
            if should_park && !is_parked {
                is_parked = true;
                bridge.hit_visible = false;
                bridge.probe_drop = false;
                banner = Banner::default();
                update_activity(ProviderActivity::Parked);
                renderer.update_capture(false, false);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            } else if !should_park && is_parked {
                is_parked = false;
                dirty = true;
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }

        let share_tab = matches!(tools_sub, ToolsSubTab::Shelf | ToolsSubTab::Clips)
            && !is_parked && !fullscreen_hidden && mode == IslandMode::Expanded && tab == ExpandedTab::Tools && !drop_ready;
        if !share_tab {
            sharing = None;
            share_pending = None;
        } else if let Some(rx) = &share_pending {
            match rx.try_recv() {
                Err(crossbeam_channel::TryRecvError::Empty) => {}
                result => {
                    share_pending = None;
                    dirty = true;
                    if let Ok(Ok(share)) = result {
                        sharing = Some(share);
                    } else {
                        messages.push(ToastState {
                            error: true,
                            title: ToastText::Key("qr_failed"),
                            body: ToastText::Key(if tools_sub == ToolsSubTab::Shelf { "qr_network" } else { "qr_limit" }),
                            remaining_sec: 4.,
                        });
                    }
                }
            }
        }
        if sharing.as_ref().is_some_and(|share| match share {
            Share::File(transfer) => tools_sub != ToolsSubTab::Shelf || transfer.ended(),
            Share::Text(_) => tools_sub != ToolsSubTab::Clips,
        }) {
            sharing = None;
            dirty = true;
        }
        let camera_visible = !is_parked && !fullscreen_hidden && mode == IslandMode::Expanded && tab == ExpandedTab::Tools
            && tools_sub == ToolsSubTab::Camera && !drop_ready;
        if !camera_visible && booth.view.phase != island_core::booth::Phase::Off {
            launches.forget(|t| matches!(t, Target::Photo(_)));
            booth.close();
            renderer.clear_camera();
            dirty = true;
        }
        if camera_visible && banner.active.is_some() {
            banner.dismiss(PHOTO_NOTICE_ID);
        }
        let saving_in_background = booth.saving_while_closed();
        if booth.poll() {
            dirty = true;
            if saving_in_background && booth.hidden_photo().is_some()
                && !camera_visible && !is_parked && !fullscreen_hidden && !bridge.session.inactive()
            {
                banner.push(island_core::notification::Notice::photo_saved());
            }
            if !camera_visible && !bridge.session.inactive() && booth.hidden_failure() {
                messages.push(ToastState {
                    error: true, title: ToastText::Key("camera"),
                    body: ToastText::Key("photo_failed"), remaining_sec: 3.,
                });
            }
        }
        if camera_visible && booth.restore() {
            copy_feedback = None;
            dirty = true;
        }
        // Parked frames return before hover polling. Drop both counter
        // subscriptions here, including during a fullscreen volume-only HUD.
        if is_parked || fullscreen_hidden || interrupted {
            quick_monitor = None;
            quick_hover = Default::default();
            edge_hover = Default::default();
            edge_brightness.leave();
            edges_enabled = false;
            presented_edge = None;
            bridge.hovered = false;
        }
        if is_parked || fullscreen_hidden || interrupted || mode != IslandMode::Expanded || tab != ExpandedTab::System || drop_ready {
            hardware = None;
            settings = SettingsPage::Home;
        }
        if let Some(monitor) = &mut hardware { dirty |= monitor.poll(); }

        if !is_parked && last_topmost.elapsed() >= Duration::from_millis(1000) {
            last_topmost = Instant::now();
            ensure_topmost(hwnd);
        }

        if is_parked {
            trace_state = Some(SampleState::Mixed);
            unsafe {
                let _ = MsgWaitForMultipleObjectsEx(None, if tray.popup_open() { 16 } else { 120 }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            last_frame = Instant::now();
            continue;
        }

        // A fullscreen volume change exposes only the transient, click-through HUD.
        let mode = if volume_only { IslandMode::Compact } else { mode };
        if volume_only {
            sp_expand.snap(0.0);
        }

        // 9. Top-edge hover wake, Smart Tab-Strip Auto-Dodge & 1:1 SDF click-through logic
        progress.mark(Step::Layout);
        let mut cur_pt = POINT::default();
        let (lx_cur, ly_cur, has_cur) = if unsafe { GetCursorPos(&mut cur_pt) }.is_ok() {
            let _ = unsafe { ScreenToClient(hwnd, &mut cur_pt) };
            (
                cur_pt.x as f32 / bridge.dpi_scale,
                cur_pt.y as f32 / bridge.dpi_scale,
                true,
            )
        } else {
            (-1000.0, -1000.0, false)
        };
        let in_stage_box = has_cur && (-16.0..=STAGE_W + 16.0).contains(&lx_cur) && (-8.0..=STAGE_H + 16.0).contains(&ly_cur);
        let cursor_in_top_zone = has_cur && (lx_cur - STAGE_W * 0.5).abs() <= 90.0 && (-2.0..=14.0).contains(&ly_cur);
        let inside_island_now = has_cur && bridge.contains_pixel(lx_cur, ly_cur);

        let tab_guard_enabled = TabGuard::enabled_for_drag(config.cursor_yield, preview.count);
        if has_cur
            && tab_guard.needs_top_bar(
                ly_cur,
                inside_island_now,
                tab_guard_enabled && mode != IslandMode::Expanded,
            )
        {
            if last_fg_check.is_none_or(|last| last.elapsed() >= Duration::from_millis(80)) {
                last_fg_check = Some(Instant::now());
                let center_sx = bridge.stage_left + (STAGE_W * 0.5 * bridge.dpi_scale).round() as i32;
                window_under_top = has_top_bar_window_under(hwnd, mon_rect, center_sx);
            }
        } else {
            last_fg_check = None;
            window_under_top = false;
        }
        let lbutton_down_now = (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0;
        let alt_down_now = (unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } as u16 & 0x8000) != 0;
        let now_sec = start_instant.elapsed().as_secs_f32();
        // Only OLE can confirm CF_HDROP. Briefly expose the narrow top strip
        // during an external drag, then pass rejected formats through until release.
        bridge.probe_drop = !volume_only && registration.as_ref().is_some_and(|r| r.can_probe(lbutton_down_now))
            && !bridge.mouse_down && has_cur
            && ((lx_cur - STAGE_W * 0.5).abs() < 116.0 && (0.0..=42.0).contains(&ly_cur)
                || inside_island_now);
        let moving_to_tool = !alt_down_now && (!lbutton_down_now || bridge.mouse_down)
            && quick_hover.approaching_row(
                inside_island_now, lx_cur - bridge.layout.center_x,
                ly_cur - bridge.layout.top_y, sp_width.target,
            );
        let tab_dodge_active = has_cur
            && tab_guard.step(
                now_sec,
                lx_cur,
                ly_cur,
                bridge.layout.center_x,
                bridge.layout.width * 0.5,
                inside_island_now,
                mode == IslandMode::Expanded || moving_to_tool,
                tab_guard_enabled,
                window_under_top,
                lbutton_down_now,
                alt_down_now,
            );

        if (inside_island_now || cursor_in_top_zone) && !tab_dodge_active {
            last_hover_at = Some(Instant::now());
            bridge.cursor_xy = [lx_cur, ly_cur];
        }
        bridge.hovered = inside_island_now && !tab_dodge_active;
        let hover_awake = !tab_dodge_active
            && (inside_island_now
                || cursor_in_top_zone
                || last_hover_at.is_some_and(|t| t.elapsed() < Duration::from_millis(750)));

        let clock_now = Instant::now();
        let showing_clocks = mode == IslandMode::Expanded && tab == ExpandedTab::Tools && tools_sub == ToolsSubTab::Focus;
        if showing_clocks || stopwatch.running() {
            let next = stopwatch.elapsed(clock_now).as_secs();
            dirty |= next != stopwatch_secs && (mode != IslandMode::Expanded || showing_clocks);
            stopwatch_secs = next;
        }
        let notice_dt = last_frame.elapsed().as_secs_f32().min(0.1);
        let dt = last_frame.elapsed().as_secs_f32().clamp(0.001, 0.05);
        last_frame = Instant::now();

        if drop_ready {
            suction = None;
        }
        let mut animating = false;
        if let Some(anim) = &mut suction {
            if !anim.step(dt) { suction = None; }
            animating = true;
        }
        let receiving = suction.is_some_and(|anim| anim.receiving());
        let show_notice = mode != IslandMode::Expanded && !vol_hud_on && !drop_ready && suction.is_none();
        let notice_paused = bridge.hovered || tab_dodge_active || sp_drop.value < 0.9;
        let update_visible = !drop_ready && suction.is_none() && !vol_hud_on;
        update_banner.tick(notice_dt, !update_visible || notice_paused);
        let update_notice = update_banner.active.as_ref().filter(|_| update_visible);
        banner.tick(notice_dt, !show_notice || notice_paused || update_notice.is_some());
        let expanded_update = update_notice.filter(|_| mode == IslandMode::Expanded
            && !(tab == ExpandedTab::System && hardware.is_none() && settings == SettingsPage::Home
                && available_update.is_some()));
        let notice = if show_notice { update_notice.or(banner.active.as_ref()) } else { None };
        let notice_key = if expanded_update.is_some() || (show_notice && update_notice.is_some()) {
            update_banner.display_key()
        } else if show_notice {
            banner.display_key()
        } else {
            None
        };
        dirty |= notice_key != presented_notice;
        let notice_elapsed = if update_notice.is_some() { update_banner.elapsed } else { banner.elapsed };
        let allow_volume_footer = mode == IslandMode::Expanded && tab != ExpandedTab::AudioMixer
            && expanded_update.is_none() && !drop_ready && suction.is_none();
        // Hovering another control must not pin a footer indefinitely.
        let expanded = mode == IslandMode::Expanded;
        let covered = drop_ready || suction.is_some() || notice.is_some() || expanded_update.is_some()
            || vol_hud_on || sp_vol_hud.value > 0.05 || fullscreen_hidden || is_parked;
        let over_feedback = bridge.hovered && (!expanded ||
            ly_cur >= sp_top_y.value + sp_height.value - island_render::ui_pass::VOLUME_FOOTER_HEIGHT);
        let paused = covered || over_feedback || tab_dodge_active || sp_drop.value < 0.9
            || (expanded && sp_expand.value < 0.95);
        if messages.tick(notice_dt, paused) {
            toast_elapsed = 0.;
            dirty = true;
        } else if !covered && !tab_dodge_active && sp_drop.value > 0.9 && messages.is_presented() {
            // Keep long text moving while the pointer holds the timeout.
            toast_elapsed += notice_dt;
        }
        let now_toast_active = messages.current().is_some() && !covered;
        let base_should_show = notice.is_some() || drop_ready || suction.is_some() || !config.auto_hide_when_idle
            || mode == IslandMode::Expanded
            || media.active
            || pomodoro.running
            || stopwatch.running()
            || now_toast_active
            || agents.has_live_activity()
            || notes.pinned().is_some()
            || caffeine.minutes().is_some()
            || privacy.mic_active
            || privacy.cam_active
            || vol_hud_on
            || hover_awake
            || Instant::now() < welcome_until;
        let clock_visible = mode == IslandMode::Idle && base_should_show && !tab_dodge_active
            && !vol_hud_on && notice.is_none() && !now_toast_active && !drop_ready;
        if !clock_visible || std::mem::take(&mut bridge.clock_changed) {
            clock.next = None;
        }
        if clock_visible && clock.next.is_none_or(|next| clock_now >= next) {
            let mut local = windows_sys::Win32::Foundation::SYSTEMTIME::default();
            unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut local) };
            dirty |= clock.refresh(clock_now, local);
        }
        let should_show = base_should_show && (!tab_dodge_active || vol_hud_on);

        let show_mixer_brightness = mode == IslandMode::Expanded && tab == ExpandedTab::AudioMixer
            && should_show && !is_parked && !fullscreen_hidden && !bridge.session.inactive() && !drop_ready;
        if show_mixer_brightness && (!mixer_brightness_visible || refresh || repositioned) {
            // An old reading may be stale after the panel was closed or the
            // display changed. Wait for a fresh read before accepting input.
            brightness = BrightnessState::default();
            mixer_brightness_pending = cmd_tx.send(edge_brightness.refresh(
                displays[current_display].brightness_target(displays.len() == 1),
            )).is_ok();
            dirty = true;
        } else if !show_mixer_brightness {
            mixer_brightness_pending = false;
        }
        mixer_brightness_visible = show_mixer_brightness;

        sp_drop.set_target(if should_show { 1.0 } else { 0.0 });

        let can_hover = should_show && !is_parked && !fullscreen_hidden && !bridge.session.inactive()
            && mode != IslandMode::Expanded && sp_expand.value < 0.05
            && !drop_ready && suction.is_none() && notice.is_none() && !tray.popup_open() && !now_toast_active;
        let allow_edges = can_hover && !quick_hover.is_open() && !tab_dodge_active;
        let over_button = hit_zones.iter().rev().any(|z| {
            z.id != HitZoneId::IslandBody && z.contains(lx_cur, ly_cur)
        });
        let edge = edge_hover.update(clock_now, &bridge.layout,
            (allow_edges && bridge.hovered && !over_button && !lbutton_down_now).then_some([lx_cur, ly_cur]));
        if edge_hover.target() != Some(Edge::Brightness) {
            edge_brightness.leave();
        } else if edge == Some(Edge::Brightness) && edge_brightness.start() {
            let _ = cmd_tx.send(edge_brightness.refresh(displays[current_display].brightness_target(displays.len() == 1)));
        }
        // Re-check hover after pumping input. A late read must not change
        // brightness if the pointer left or the session was interrupted.
        if brightness_reply == Some(edge_brightness.ticket)
            && let Some(level) = edge_brightness.finish(brightness)
            && let Some(cmd) = request_brightness(&mut brightness, &mut brightness_revision, level)
        {
            let _ = cmd_tx.send(cmd);
            dirty = true;
        }
        dirty |= presented_edge != edge;
        if !allow_edges {
            dirty |= edge_motion.side.is_some();
            edge_motion = Default::default();
        } else {
            animating |= edge_motion.step(edge, dt);
        }
        let quick_open = quick_hover.update(clock_now,
            can_hover && !vol_hud_on && sp_vol_hud.value < 0.05
                && !config.quick_tools.is_empty() && edge_hover.target().is_none(),
            bridge.hovered.then_some([lx_cur, ly_cur]), lbutton_down_now);
        if edge_motion.side == Some(Edge::Hardware) || (quick_open && config.quick_tools.contains(&island_core::quick::Tool::Hardware)) {
            let lightweight = quick_monitor.get_or_insert_with(island_providers::hardware::Monitor::quick);
            dirty |= lightweight.poll();
        } else {
            quick_monitor = None;
        }

        // 10. Update Spring Targets
        let is_notch = config.shape_mode == ShapeMode::MacBookNotch;
        let has_split = edge_motion.side.is_none() && !now_toast_active && !quick_open && !vol_hud_on && notice.is_none() && !drop_ready && !is_notch && mode != IslandMode::Expanded && agents.has_live_activity();

        let (t_w, t_h, t_r, t_top) = match mode {
            IslandMode::Expanded => (
                if is_notch { 404.0 } else { 392.0 },
                (if is_notch { 178.0 } else { 174.0 })
                    + if expanded_update.is_some() { island_render::ui_pass::UPDATE_FOOTER_HEIGHT }
                      else if now_toast_active || (allow_volume_footer && vol_hud_on) { island_render::ui_pass::VOLUME_FOOTER_HEIGHT } else { 0.0 }
                    + match tab {
                        ExpandedTab::AudioMixer => {
                            use island_core::audio_output::OutputPanel;
                            6.0 + 22. * (audio.sessions.len().clamp(1, OutputPanel::APP_ROWS) - 1) as f32 + if audio.sessions.len() > OutputPanel::APP_ROWS {
                                OutputPanel::APP_FOOTER
                            } else { 0.0 }
                        },
                        ExpandedTab::System if settings == SettingsPage::Pins => 107.,
                        ExpandedTab::System if settings == SettingsPage::Appearance => if config.material_mode == MaterialMode::LiquidGlass {76.} else {22.},
                        ExpandedTab::System if settings == SettingsPage::General => 104.,
                        ExpandedTab::System if hardware.is_some() => 65.0,
                        ExpandedTab::System => {
                            let base = if available_update.is_some() && installing.is_none() { 96. } else { 65. };
                            base + if weather.is_some() { 19. } else { 0. }
                        }
                        ExpandedTab::Tools if sharing.is_some() => 104.,
                        ExpandedTab::Tools if tools_sub == ToolsSubTab::Shelf && !shelf.items.is_empty() => {
                            if shelf.selected.is_empty() && !shelf_zip_busy && !image_busy { 1. }
                            else if island_core::shelf::selected_image(&shelf.items, &shelf.selected).is_some() { 47. } else { 24. }
                        }
                        ExpandedTab::Tools if tools_sub == ToolsSubTab::Notes => 42.0,
                        ExpandedTab::Tools if tools_sub == ToolsSubTab::Focus => 18.0,
                        ExpandedTab::Tools if tools_sub == ToolsSubTab::Camera => {
                            use island_core::booth::Phase;
                            if booth.view.frame.is_none() && matches!(booth.view.phase, Phase::Saved | Phase::Missing | Phase::SaveFailed | Phase::Recoverable | Phase::Saving) {
                                0.
                            } else { 104. }
                        },
                        _ => 0.0,
                    },
                if is_notch { 18.0 } else { 28.0 },
                if is_notch { 0.0 } else { 6.0 },
            ),
            IslandMode::Compact => (
                if is_notch {
                    if bridge.hovered { 222.0 } else { 212.0 }
                } else if bridge.hovered {
                    204.0
                } else {
                    194.0
                },
                if is_notch {
                    if bridge.hovered { 32.0 } else { 30.0 }
                } else if bridge.hovered {
                    30.0
                } else {
                    28.0
                },
                if is_notch { 10.0 } else { 14.0 },
                if is_notch { 0.0 } else { 4.0 },
            ),
            IslandMode::Idle | IslandMode::Parked => (
                if is_notch {
                    (if bridge.hovered { 148.0 } else { 138.0 })
                        + if agents.has_live_activity() || pomodoro.running { 28.0 } else { 0.0 }
                } else if bridge.hovered {
                    136.0
                } else {
                    126.0
                },
                if is_notch {
                    if bridge.hovered { 30.0 } else { 28.0 }
                } else if bridge.hovered {
                    28.0
                } else {
                    26.0
                },
                if is_notch { 10.0 } else { 13.0 },
                if is_notch { 0.0 } else { 4.0 },
            ),
        };

        let (t_w, t_h, t_r) = if drop_ready || receiving {
            (244.0, 46.0, if is_notch { 13.0 } else { 23.0 })
        } else if notice.is_some_and(|n| n.is_saved_photo()) {
            (222., 36., if is_notch { 12. } else { 18. })
        } else if notice.is_some() {
            (356.0, 75.0, if is_notch { 15.0 } else { 23.0 })
        } else if edge_motion.side.is_none() && (vol_hud_on || sp_vol_hud.value > 0.05) && mode != IslandMode::Expanded {
            (if is_notch { 222.0 } else { 210.0 }, t_h, t_r)
        } else if now_toast_active && mode != IslandMode::Expanded {
            (302., t_h, t_r)
        } else if mode != IslandMode::Expanded {
            let shelf_width = if shelf.items.is_empty() { 0.0 } else { 38.0 };
            let mic_width = if privacy.mic_active || mic_muted == Some(true) { 46.0 } else { 0.0 };
            let cup_width = if caffeine.minutes().is_some() { 28.0 } else { 0.0 };
            let pin_width = if notes.pinned().is_some() { 132.0 } else { 0.0 };
            let clock_width = if stopwatch.running() { 82.0 } else { 0.0 };
            (t_w + f32::from(config.compact_extra_width.min(80)) + shelf_width + mic_width + cup_width + pin_width + clock_width, t_h, t_r)
        } else {
            (t_w, t_h, t_r)
        };
        let (t_w, t_r) = if quick_open {
            use island_core::quick::{open_row, row_width};
            let width = t_w.max(row_width(&config.quick_tools));
            open_row(&mut sp_width, &mut sp_height, width);
            (width, if is_notch { 15. } else { 23. })
        } else {
            if (sp_width.target - t_w).abs() > 0.5 || sp_height.target == island_core::quick::ROW_HEIGHT {
                let (stiffness, damping) = if t_w > sp_width.value { (340., 27.) } else { (420., 34.) };
                sp_width.set_preset(stiffness, damping);
                sp_height.set_preset(stiffness, damping);
            }
            sp_width.set_target(t_w);
            sp_height.set_target(t_h);
            (t_w, t_r)
        };
        sp_radius.set_target(t_r);
        sp_top_y.set_target(t_top);
        sp_notch.set_target(if is_notch { 1.0 } else { 0.0 });
        sp_mat.set_target(if config.material_mode == MaterialMode::Obsidian {
            1.0
        } else {
            0.0
        });
        sp_expand.set_target(if mode == IslandMode::Expanded && !receiving && !drop_ready { 1.0 } else { 0.0 });
        sp_compact.set_target(if mode == IslandMode::Compact { 1.0 } else { 0.0 });

        if has_split {
            let orb_r = t_h * 0.48;
            sp_sub_r.set_target(orb_r);
            sp_sub_x.set_target(STAGE_W * 0.5 + t_w * 0.5 + orb_r + 8.0);
        } else {
            sp_sub_r.set_target(0.0);
            sp_sub_x.set_target(STAGE_W * 0.5 + t_w * 0.5 - 10.0);
        }

        // Smart Cursor Yield & 1:1 SDF Click-Through
        sp_yield.set_target(if tab_dodge_active && !vol_hud_on { 0.0 } else { 1.0 });
        sp_cur_light.set_target(if !tab_dodge_active && (inside_island_now || cursor_in_top_zone) {
            1.0
        } else {
            0.0
        });

        // Subtle Magnetic Reach toward cursor when nearby outside Floating Pill
        let (reach_tx, reach_ty) = if drop_ready {
            (((drop_cursor[0] - STAGE_W * 0.5) * 0.06).clamp(-7.0, 7.0),
             if is_notch { 0.0 } else { (drop_cursor[1] * 0.07).clamp(0.0, 3.0) })
        } else if config.magnetic_reach
            && !is_notch
            && mode != IslandMode::Expanded
            && !tab_dodge_active
            && sp_drop.value > 0.85
            && has_cur
            && !inside_island_now
        {
            let hw = sp_width.value * 0.5;
            let hh = sp_height.value * 0.5;
            let cy_base = sp_top_y.value + hh;
            let dx_edge = (lx_cur - STAGE_W * 0.5).abs() - hw;
            let dy_edge = (ly_cur - cy_base).abs() - hh;
            let edge_dist = (dx_edge.max(0.0).powi(2) + dy_edge.max(0.0).powi(2)).sqrt();
            if edge_dist > 0.0 && edge_dist < 95.0 {
                let k = 1.0 - edge_dist / 95.0;
                let dir_x = (lx_cur - STAGE_W * 0.5) / ((lx_cur - STAGE_W * 0.5).abs().max(24.0));
                let dir_y = ((ly_cur - cy_base) / 36.0).clamp(-0.35, 1.0);
                (dir_x * 2.5 * k, dir_y * 2.0 * k)
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };
        sp_reach_x.set_target(reach_tx);
        sp_reach_y.set_target(reach_ty);

        animating |= sp_width.step(dt);
        animating |= sp_height.step(dt);
        animating |= sp_top_y.step(dt);
        animating |= sp_radius.step(dt);
        animating |= sp_notch.step(dt);
        animating |= sp_mat.step(dt);
        animating |= sp_expand.step(dt);
        animating |= sp_compact.step(dt);
        animating |= sp_sub_x.step(dt);
        animating |= sp_sub_r.step(dt);
        animating |= sp_yield.step(dt);
        animating |= sp_cur_light.step(dt);
        animating |= sp_vol_hud.step(dt);
        let velocity = if bridge.last_cursor_sample.2.elapsed() < Duration::from_millis(60) {
            bridge.drag_vel_x
        } else { 0. };
        animating |= slider_motion.step(active_drag_zone.map(|z| z.zone.id), velocity, dt);
        animating |= sp_reach_x.step(dt);
        animating |= sp_reach_y.step(dt);
        animating |= sp_drop.step(dt);

        // Water-droplet drop-in kinematics: vertical drop + volume-preserving squash & stretch + ceiling meniscus
        let drop_t = sp_drop.value.clamp(-0.05, 1.25);
        let drop_vel = sp_drop.velocity;
        let hidden_y = -(sp_height.value.max(36.0) + 12.0);
        let eff_top_y = hidden_y + (sp_top_y.value - hidden_y) * drop_t;

        // Stretch vertically while falling fast (vel > 0), squash wide on rebound (vel < 0 near bottom)
        let stretch = (drop_vel * 0.045).clamp(-0.12, 0.14) * (1.0 - sp_expand.value);
        let squash = suction.map_or(0.0, |anim| anim.squash());
        let eff_width = (sp_width.value / (1.0 - squash) * (1.0 - stretch * 0.65)).max(40.0);
        let eff_height = (sp_height.value * (1.0 - squash) * (1.0 + stretch)).max(24.0);
        let drop_opacity = ((drop_t - 0.03) / 0.25).clamp(0.0, 1.0);

        let meniscus_k = if !is_notch && drop_t > 0.02 && drop_t < 0.88 {
            let t_norm = ((drop_t - 0.45) / (0.88 - 0.45)).clamp(0.0, 1.0);
            let smooth = t_norm * t_norm * (3.0 - 2.0 * t_norm);
            28.0 * (1.0 - smooth)
        } else {
            0.0
        };

        let next_layout = PillLayout {
            center_x: STAGE_W * 0.5,
            top_y: if drop_opacity <= 0.01 { -80.0 } else { eff_top_y },
            width: eff_width,
            height: eff_height,
            corner_radius: sp_radius.value.max(4.0),
            ear_radius: 8.5 + 3.5 * sp_expand.value.clamp(0.0, 1.0),
            notch_blend: sp_notch.value.clamp(0.0, 1.0),
            bevel_px: config.glass_bevel_px,
            sub_center_x: sp_sub_x.value,
            sub_center_y: eff_top_y + eff_height.min(44.0) * 0.5,
            sub_half_span: 0.,
            sub_radius: if drop_opacity > 0.2 { sp_sub_r.value.max(0.0) } else { 0.0 },
            metaball_k: 9.5,
            ceiling_meniscus_k: meniscus_k,
            reach_x: sp_reach_x.value,
            reach_y: sp_reach_y.value,
        };

        // Keep the detached preview out of the presented Win32 hit shape.
        let mut body = next_layout;
        if edge_motion.side.is_some() { body.sub_radius = 0.; }
        let glass_layout = edge_motion.layout(&body);
        let accent_strength = if media.active {
            0.55
        } else if agents.pending_permission.is_some() {
            0.70
        } else {
            0.18
        };
        let accent_rgb = if agents.pending_permission.is_some() {
            [1.0, 0.65, 0.18]
        } else if media.active {
            media.accent_rgb
        } else {
            [0.35, 0.72, 1.0]
        };

        let time_sec = start_instant.elapsed().as_secs_f32();
        // The countdown is only visible on the main settings page. Do not
        // redraw the idle clock, other tabs or the tray on each timer tick.
        let awake_seconds = if mode == IslandMode::Expanded && tab == ExpandedTab::System
            && settings == SettingsPage::Home && hardware.is_none()
        {
            caffeine.remaining_seconds(clock_now)
        } else { None };
        dirty |= awake_seconds != displayed_awake_seconds;
        displayed_awake_seconds = awake_seconds;
        let snap = UiSnapshot {
            mode,
            tab,
            tools_sub,
            booth: &booth.view,
            hardware: hardware.as_ref().map(|m| &m.stats),
            drive_page,
            notes: &notes,
            note_focused,
            note_selection: note_input.selection,
            note_preview: note_input.preview.as_ref().map(|(s, pos)| (s.as_str(), *pos)),
            tool_page: match tools_sub {
                ToolsSubTab::Clips => clips_page,
                ToolsSubTab::Notes => notes.page,
                _ => shelf_page,
            },
            expand_t: sp_expand.value,
            compact_t: sp_compact.value,
            drop_opacity,
            yield_fade: sp_yield.value,
            time_sec,
            dt_sec: dt,
            cursor_xy: bridge.cursor_xy,
            layout: &glass_layout,
            config: &config,
            locale: &locale,
            media: &media,
            audio: &audio,
            outputs: &outputs,
            privacy: &privacy,
            mic_muted,
            caffeine: caffeine.minutes(),
            awake_seconds,
            update_version: available_update.as_ref().map(|update| update.tag()),
            download_percent,
            settings, shortcut_error, weather,
            quick_open,
            edge: edge_motion.side,
            quick_stats: quick_monitor.as_ref().map(|m| &m.stats),
            battery: &battery,
            idle_time: &clock.time,
            idle_date: &clock.date,
            brightness: &brightness,
            brightness_pending: edge_brightness.pending || mixer_brightness_pending,
            startup_pending: tray.startup_pending(),
            agents: &agents,
            shelf: &shelf.items,
            selected_files: &shelf.selected,
            shelf_zip_busy,
            image_busy,
            export_feedback: export_feedback.and_then(|(key, until)| (time_sec < until).then_some(key)),
            qr: sharing.as_ref().map(Share::view),
            drop_count: preview.count,
            suction,
            clips: &clips,
            stopwatch_running: stopwatch.running(),
            stopwatch_secs,
            pomodoro: &pomodoro,
            palette: &palette,
            toast: messages.current().filter(|_| now_toast_active),
            toast_elapsed,
            notice,
            expanded_update,
            notice_elapsed,
            copy_feedback: if camera_visible {
                booth.copy_feedback()
            } else {
                copy_feedback.and_then(|(ok, until)| (time_sec < until).then_some(ok))
            },
            keyboard_focus: navigation.0,
            active_drag_id: active_drag_zone.map(|z| z.zone.id).or_else(|| pressed_zone.filter(|z|
                bridge.mouse_down && matches!(z, HitZoneId::QuickDrag(_) | HitZoneId::CameraShutter))) ,
            slider_motion,
            live_capture_active: false,
            volume_hud_alpha: if edge_motion.side.is_none() && (mode != IslandMode::Expanded || allow_volume_footer) { sp_vol_hud.value.clamp(0.0, 1.0) } else { 0.0 },
        };

        let visible = drop_opacity > 0.01;
        if trace_frames {
            let material = config.material_mode;
            let live = config.live_backdrop_capture;
            let panel = (mode == IslandMode::Expanded).then_some(tab);
            let tool = (panel == Some(ExpandedTab::Tools)).then_some(tools_sub);
            let view = (mode, material, visible, live, quick_open, panel, tool);
            if trace_view != Some(view) {
                let initial = trace_view.is_none();
                trace_view = Some(view);
                tracing::info!(
                    process_id = std::process::id(), initial, ?mode, ?material, visible, live,
                    quick_open, ?tab, ?tools_sub, "frame view"
                );
            }
        }
        // An open panel keeps its providers responsive, but a settled backdrop
        // only needs the idle capture cadence.
        let player_visible = media_motion(mode, tab, media.playing, notice.is_some()
            || now_toast_active || vol_hud_on || sp_vol_hud.value > 0.05);
        let capture_interactive = drop_ready || animating || bridge.hovered
            || active_drag_zone.is_some() || cursor_in_top_zone || player_visible;
        let interactive = capture_interactive || mode == IslandMode::Expanded;
        update_activity(if !visible {
            ProviderActivity::Idle
        } else if mode == IslandMode::Expanded && tab == ExpandedTab::AudioMixer {
            ProviderActivity::Mixer
        } else if player_visible {
            ProviderActivity::Spectrum
        } else if interactive {
            ProviderActivity::Active
        } else {
            ProviderActivity::Idle
        });
        progress.mark(Step::Capture);
        dirty |= renderer.update_capture(
            visible && !volume_only && frames.misses < 4 && !frames.failed && config.material_mode != MaterialMode::Obsidian,
            capture_interactive,
        );
        let pointer = (bridge.hovered || sp_cur_light.value > 0.02).then_some(bridge.cursor_xy);
        let feedback = (now_toast_active, snap.copy_feedback.is_some() || snap.export_feedback.is_some(),
            outputs.feedback.as_ref().is_some_and(|(_, end)| time_sec < *end));
        dirty |= pointer != last_pointer || feedback != last_feedback;
        last_pointer = pointer;
        last_feedback = feedback;
        let frame_now = Instant::now();
        // The orb only pulses its opacity. Keep spring and input animation on the
        // regular frame cadence while limiting updates for a settled orb.
        let orb_pulse = has_split && agents.pending_permission.is_none();
        dirty |= orb_pulse && frames.orb_pulse_due(frame_now);
        let active_motion = drop_ready || animating || player_visible || renderer.has_scrolling_text();
        if frames.needs_render(visible, dirty, active_motion)
            && frames.ready(frame_now)
        {
            progress.mark(Step::Render);
            let result = renderer.render_frame(
                &snap,
                sp_mat.value.clamp(0.0, 1.0),
                bridge.cursor_xy,
                sp_cur_light.value.clamp(0.0, 1.0),
                accent_rgb,
                accent_strength,
                &mut frame_zones,
            );
            if trace_frames {
                max_render_us = max_render_us.max(frame_now.elapsed().as_micros() as u64);
            }
            if matches!(result, Ok(true)) {
                messages.presented(visible && now_toast_active);
                presented_notice = notice_key;
                presented_edge = edge;
                edges_enabled = allow_edges && !quick_open;
                presented_route = audio_route;
                bridge.layout = body;
                bridge.hit_visible = visible && !volume_only && drop_opacity * sp_yield.value > 0.15;
                std::mem::swap(&mut hit_zones, &mut frame_zones);
                frames.presented_at(Instant::now(), visible, active_motion);
                if std::mem::take(&mut first_frame) {
                    island_providers::updater::acknowledge_update_startup();
                }
                presentations = presentations.saturating_add(1);
                if editor_open {
                    let zone = hit_zones.iter().find(|z| visible && z.id == HitZoneId::NoteInput);
                    note_input.place(zone, bridge.dpi_scale);
                }
                bridge.text_targets.clear();
                bridge.text_targets.extend(hit_zones.iter().filter(|z| matches!(z.id,
                    HitZoneId::ToolsSubNotes | HitZoneId::NoteInput
                )).cloned());
                bridge.over_interactive_widget = hit_zones.iter().rev().any(|z| {
                    z.id != HitZoneId::IslandBody && z.contains(bridge.cursor_xy[0], bridge.cursor_xy[1])
                });
            } else {
                // Preserve hit targets from the last displayed frame and retry even if static.
                if let Err(err) = &result {
                    if !frames.failed { tracing::warn!("Frame failed: {err}"); }
                }
                if result.is_err() { failed = failed.saturating_add(1); }
                else { dropped = dropped.saturating_add(1); }
                frames.defer(Instant::now(), result.is_err());
                // A removed device may never signal its latency handle again.
                if result.is_err() || frames.misses >= 10 {
                    renderer.check_device();
                }
            }
        }

        // Window styles and WM_NCHITTEST must follow the same presented frame.
        let inside_presented = has_cur && bridge.contains_pixel(lx_cur, ly_cur);
        let want_clickthrough = volume_only || !bridge.probe_drop && !drop_ready
            && (tab_dodge_active || !inside_presented);
        if want_clickthrough != is_clickthrough {
            is_clickthrough = want_clickthrough;
            set_clickthrough(hwnd, is_clickthrough);
        }

        if trace_frames {
            let next = if !visible && !media.playing && !should_show && !animating {
                SampleState::HiddenIdle
            } else if animating || drop_ready || now_toast_active || notice.is_some() || expanded_update.is_some()
                || has_split || pomodoro.running || bridge.hovered || vol_hud_on {
                SampleState::Mixed
            } else if visible && mode == IslandMode::Compact && media.active && media.playing {
                SampleState::CompactPlayback
            } else if visible && mode == IslandMode::Expanded && config.material_mode == MaterialMode::LiquidGlass {
                SampleState::ExpandedLiquidGlass
            } else if visible && config.material_mode == MaterialMode::Obsidian && !active_motion
                && mode == IslandMode::Idle && !media.playing {
                SampleState::ObsidianIdle
            } else {
                SampleState::Mixed
            };
            trace_state = Some(next.merge(trace_state));
        }
        if trace_frames && frame_sample.elapsed() >= Duration::from_secs(2) {
            let total = renderer.capture_count();
            let captured = total.wrapping_sub(capture_start);
            capture_start = total;
            let scenario = trace_state.take().unwrap_or(SampleState::Mixed);
            let elapsed_ms = frame_sample.elapsed().as_millis() as u64;
            tracing::info!(
                process_id = std::process::id(), ?scenario, elapsed_ms, captured,
                presentations, dropped, failed, input_samples, max_queue_ms, max_render_us, material = ?config.material_mode,
                ?mode, ?tab, visible, animating, dirty, has_split, active_motion,
                hover = bridge.hovered, media = media.active, playing = media.playing,
                toast = now_toast_active, timer = pomodoro.running,
                fps = presentations as f32 / frame_sample.elapsed().as_secs_f32(),
                "frame sample"
            );
            frame_sample = Instant::now();
            presentations = 0;
            input_samples = 0;
            max_queue_ms = 0;
            max_render_us = 0;
            dropped = 0;
            failed = 0;
        }
        progress.mark(Step::Wait);
        // Never wait indefinitely for the desktop compositor on the UI thread.
        let moving = active_motion && (visible || should_show);
        let (mut wait, use_timer) = frames.message_wait(moving, in_stage_box, last_frame.elapsed(), Instant::now());
        if tray.popup_open() { wait = wait.min(Duration::from_millis(16)); }
        if visible && orb_pulse && frames.retry_after.is_none() {
            wait = wait.min(Duration::from_millis(frames.orb_pulse_wait_ms(Instant::now()).into()));
        }
        if !wait.is_zero() {
            let wait_ms = wait.as_nanos().div_ceil(1_000_000) as u32;
            if !(use_timer && animation_timer.as_ref().is_some_and(|timer| timer.wait(wait, wait_ms))) {
                unsafe {
                    let _ = MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
            }
        }
    }

    notes.commit();
    notes.flush();
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), ALT_PALETTE_ID);
        let _ = UnregisterHotKey(Some(hwnd), ALT_OCR_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_NOTES_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_OCR_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PIN_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_MIC_ID);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    Ok(installed_update)
}


fn offer_update(manual: bool, tag: &str, skipped: Option<&str>, deferred: Option<&str>) -> bool {
    manual || (skipped != Some(tag) && deferred != Some(tag))
}

#[allow(clippy::too_many_arguments)]
fn execute_palette_action(
    action: PaletteAction,
    launches: &mut Launches,
    cmd_tx: &Sender<IslandCommand>,
    config: &mut Config,
    tray: &TrayController,
    displays: &[monitors::Display],
    mode: &mut IslandMode,
    tab: &mut ExpandedTab,
    tools_sub: &mut ToolsSubTab,
    palette: &mut PaletteState,
    locale: &island_core::i18n::Locale,
    requested_tool: &mut Option<island_core::quick::Tool>,
    pomodoro: &mut PomodoroState,
    media: &MediaState,
    ocr_tx: &Sender<(i32, i32, i32, i32)>,
) {
    match action {
        PaletteAction::Waiting(_) | PaletteAction::Noop => {}
        PaletteAction::Lookup(request) => {
            use std::sync::atomic::{AtomicU64,Ordering};
            static NEXT:AtomicU64 = AtomicU64::new(1);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            if let Some(entry) = palette.results.first_mut() {
                entry.action = PaletteAction::Waiting(id);
                entry.title = locale.t("lookup_wait").into();
                entry.subtitle.clear();
                let _ = cmd_tx.send(IslandCommand::Lookup(id, request));
            }
        }
        PaletteAction::CopyText(text) => {
            let _ = cmd_tx.send(IslandCommand::CopyText(text));
            *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
        }
        PaletteAction::LaunchPath(path) | PaletteAction::OpenUrl(path) => {
            launches.open(path);
            *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
        }
        PaletteAction::LaunchCmd(cmd) => {
            let _ = Command::new("cmd")
                .args(["/C", &cmd])
                .creation_flags(0x0800_0000)
                .spawn();
            *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
        }
        PaletteAction::Builtin(b) => match b {
            BuiltinCmd::ToggleShape => {
                config.shape_mode = match config.shape_mode {
                    ShapeMode::FloatingPill => ShapeMode::MacBookNotch,
                    ShapeMode::MacBookNotch => ShapeMode::FloatingPill,
                };
                let _ = config.save();
                tray.sync_labels(config, displays);
            }
            BuiltinCmd::ToggleMaterial => {
                config.material_mode = match config.material_mode {
                    MaterialMode::LiquidGlass => MaterialMode::Obsidian,
                    MaterialMode::Obsidian => MaterialMode::LiquidGlass,
                };
                let _ = config.save();
                tray.sync_labels(config, displays);
            }
            BuiltinCmd::ToggleVinyl => {
                config.vinyl_artwork = !config.vinyl_artwork;
                let _ = config.save();
                tray.sync_labels(config, displays);
            }
            BuiltinCmd::TriggerOcr => {
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
                spawn_region_picker(ocr_tx.clone());
            }
            BuiltinCmd::OpenTool(tool) => *requested_tool = Some(tool),
            BuiltinCmd::OpenQuickActions => {
                *mode = IslandMode::Expanded;
                *tab = ExpandedTab::System;
            }
            BuiltinCmd::OpenNotes => {
                *mode = IslandMode::Expanded;
                *tab = ExpandedTab::Tools;
                *tools_sub = ToolsSubTab::Notes;
            }
            BuiltinCmd::OpenShelf => {
                *mode = IslandMode::Expanded;
                *tab = ExpandedTab::Tools;
                *tools_sub = ToolsSubTab::Shelf;
            }
            BuiltinCmd::OpenClips => {
                *requested_tool = Some(island_core::quick::Tool::Clipboard);
            }
            BuiltinCmd::OpenClocks => {
                *requested_tool = Some(island_core::quick::Tool::Focus);
            }
            BuiltinCmd::TogglePomodoro => {
                pomodoro.toggle();
                *tab = ExpandedTab::Tools;
                *tools_sub = ToolsSubTab::Focus;
            }
            BuiltinCmd::OpenSettings => {
                launches.open("ms-settings:");
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
            BuiltinCmd::OpenTerminal => {
                launches.open("wt.exe");
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
            BuiltinCmd::OpenExplorer => {
                launches.open("explorer.exe");
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
            BuiltinCmd::LockWorkstation => {
                let _ = Command::new("rundll32.exe")
                    .args(["user32.dll,LockWorkStation"])
                    .spawn();
            }
        },
    }
}

fn spawn_file_picker(tx: Sender<Vec<String>>) {
    std::thread::Builder::new()
        .name("pillfer-file-picker".into())
        .spawn(move || {
            let script = "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Multiselect = $true; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileNames | ForEach-Object { $_ } }";
            if let Ok(out) = Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", script])
                .creation_flags(0x0800_0000)
                .output()
            {
                if out.status.success() {
                    let paths: Vec<String> = String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !paths.is_empty() {
                        let _ = tx.send(paths);
                    }
                }
            }
        })
        .ok();
}

fn set_clickthrough(hwnd: HWND, clickthrough: bool) {
    let cur = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let next = if clickthrough {
        cur | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0
    } else {
        cur & !(WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0)
    };
    if next != cur {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

const ALT_PALETTE_ID: i32 = 6;
const ALT_OCR_ID: i32 = 7;

fn action_id(palette: bool, alternate: bool) -> i32 {
    match (palette, alternate) {
        (true, false) => HOTKEY_PALETTE_ID,
        (true, true) => ALT_PALETTE_ID,
        (false, false) => HOTKEY_OCR_ID,
        (false, true) => ALT_OCR_ID,
    }
}

fn switch_shortcut(
    cfg: &mut Config, palette: bool,
    register: impl FnOnce(bool) -> bool, unregister: impl Fn(bool) -> bool,
) -> bool {
    let (alt, unavailable) = if palette {
        (&mut cfg.alternate_palette, &mut cfg.palette_unavailable)
    } else {
        (&mut cfg.alternate_ocr, &mut cfg.ocr_unavailable)
    };
    if !register(!*alt) { return false; }
    if !*unavailable && !unregister(*alt) {
        unregister(!*alt);
        return false;
    }
    *alt = !*alt;
    *unavailable = false;
    true
}

fn register_action(hwnd: HWND, palette: bool, alternate: bool) -> bool {
    let (mods, key) = match (palette, alternate) {
        (true, false) => (MOD_ALT, VK_SPACE.0 as u32),
        (true, true) => (MOD_CONTROL | MOD_ALT, VK_SPACE.0 as u32),
        (false, false) => (MOD_CONTROL | MOD_SHIFT, b'O' as u32),
        (false, true) => (MOD_CONTROL | MOD_ALT, b'O' as u32),
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::MOD_NOREPEAT;
    unsafe { RegisterHotKey(Some(hwnd), action_id(palette, alternate), mods | MOD_NOREPEAT, key).is_ok() }
}

fn set_shortcut(hwnd: HWND, id: i32, key: u8, enable: bool) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::MOD_NOREPEAT;
    unsafe {
        if enable {
            RegisterHotKey(Some(hwnd), id, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, key as u32).is_ok()
        } else {
            UnregisterHotKey(Some(hwnd), id).is_ok()
        }
    }
}

fn window_scale(hwnd: HWND, fallback: f32) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 72 { dpi as f32 / 96.0 } else { fallback }
}

fn position_stage(hwnd: HWND, display: &monitors::Display, dpi: f32) -> Result<()> {
    let (left, top) = display.origin(STAGE_W, dpi);
    unsafe {
        SetWindowPos(
            hwnd, Some(HWND_TOPMOST), left, top,
            (STAGE_W * dpi).round() as i32, (STAGE_H * dpi).round() as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )?;
    }
    Ok(())
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowBridgeState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_COMMAND if (wparam.0 >> 16) as u32 == EN_CHANGE => {
            st.edit_changed = true;
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => {
            // Activate on the first click, before the next frame opens the editor.
            let mut pt = POINT::default();
            let text_target = unsafe { GetCursorPos(&mut pt) }.is_ok()
                && st.text_targets.iter().any(|z| z.contains(
                    (pt.x - st.stage_left) as f32 / st.dpi_scale,
                    (pt.y - st.stage_top) as f32 / st.dpi_scale,
                ));
            if st.keyboard_capture_active || text_target {
                st.return_focus.remember(hwnd);
                LRESULT(MA_ACTIVATE as isize)
            } else {
                LRESULT(MA_NOACTIVATE as isize)
            }
        }
        WM_HOTKEY => {
            st.pending_hotkeys.push(wparam.0 as i32);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut std::ffi::c_void);
            let paths = drop_target::read_paths(hdrop);
            let mut pt = POINT::default();
            if !paths.is_empty() && unsafe { DragQueryPoint(hdrop, &mut pt) }.as_bool() {
                st.pending_drop_origin = Some([pt.x as f32 / st.dpi_scale, pt.y as f32 / st.dpi_scale]);
            }
            st.pending_drops.extend(paths);
            unsafe {
                DragFinish(hdrop);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if st.keyboard_capture_active {
                let unit = wparam.0 as u16;
                if (0xd800..=0xdbff).contains(&unit) {
                    st.high_surrogate = Some(unit);
                } else {
                    for ch in char::decode_utf16(st.high_surrogate.take().into_iter().chain([unit])).flatten() {
                        if !ch.is_control() { st.pending_keys.push(KeyAction::Char(ch)); }
                    }
                }
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_KEYDOWN => {
            if st.keyboard_capture_active {
                let vk = wparam.0 as u16;
                use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LEFT, VK_RIGHT, VK_DELETE};
                if vk == b'V' as u16 && unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0 {
                    st.pending_keys.push(KeyAction::Paste);
                } else if vk == VK_LEFT.0 {
                    st.pending_keys.push(KeyAction::Left);
                } else if vk == VK_RIGHT.0 {
                    st.pending_keys.push(KeyAction::Right);
                } else if vk == VK_DELETE.0 {
                    st.pending_keys.push(KeyAction::Delete);
                } else if vk == VK_BACK.0 {
                    st.pending_keys.push(KeyAction::Backspace);
                } else {
                    editor_key(&mut st.pending_keys, vk, lparam.0, false);
                }
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            let _ = unsafe { GetWindowRect(hwnd, &mut wr) };
            let lx = (sx - wr.left) as f32 / st.dpi_scale;
            let ly = (sy - wr.top) as f32 / st.dpi_scale;
            if (st.probe_drop && (lx - STAGE_W * 0.5).abs() < 116.0 && (0.0..=42.0).contains(&ly))
                || st.contains_pixel(lx, ly) {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }
        WM_SETCURSOR => {
            let cursor_id = if st.text_targets.iter().any(|z| z.id == HitZoneId::NoteInput
                && z.contains(st.cursor_xy[0], st.cursor_xy[1])) {
                IDC_IBEAM
            } else if st.over_interactive_widget {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(hcur) = unsafe { LoadCursorW(None, cursor_id) } {
                unsafe {
                    SetCursor(Some(hcur));
                }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            let lx = ((lparam.0 as i32 & 0xFFFF) as i16 as f32) / st.dpi_scale;
            let ly = (((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as f32) / st.dpi_scale;
            let now = Instant::now();
            let dt = now.duration_since(st.last_cursor_sample.2).as_secs_f32().max(0.004);
            let dx = lx - st.last_cursor_sample.0;
            let dist = (dx.powi(2) + (ly - st.last_cursor_sample.1).powi(2)).sqrt();
            st.cursor_speed_px_s = st.cursor_speed_px_s * 0.4 + (dist / dt) * 0.6;
            st.drag_vel_x = st.drag_vel_x * 0.45 + (dx / dt) * 0.55;
            st.last_cursor_sample = (lx, ly, now);
            st.cursor_xy = [lx, ly];
            st.hovered = !st.selecting_text || st.contains_pixel(lx, ly);
            if st.mouse_down {
                st.pending_drag_pos = Some((lx, ly));
            }
            if !st.tracking_leave {
                st.tracking_leave = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            st.hovered = false;
            st.tracking_leave = false;
            if !st.selecting_text {
                st.mouse_down = false;
            }
            st.cursor_speed_px_s = 0.0;
            st.drag_vel_x = 0.0;
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let lx = ((lparam.0 as i32 & 0xFFFF) as i16 as f32) / st.dpi_scale;
            let ly = (((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as f32) / st.dpi_scale;
            st.selecting_text = st.text_targets.iter()
                .any(|z| z.id == HitZoneId::NoteInput && z.contains(lx, ly));
            st.mouse_down = true;
            st.press_origin = Some((lx, ly));
            st.pending_drag_pos = Some((lx, ly));
            if st.selecting_text {
                unsafe { let _ = SetCapture(hwnd); }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_CAPTURECHANGED
        | windows::Win32::UI::WindowsAndMessaging::WM_CANCELMODE => {
            if st.selecting_text {
                st.selecting_text = false;
                st.mouse_down = false;
                st.press_origin = None;
                st.pending_drag_pos = None;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONUP => {
            let lx = ((lparam.0 as i32 & 0xFFFF) as i16 as f32) / st.dpi_scale;
            let ly = (((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as f32) / st.dpi_scale;
            st.mouse_down = false;
            st.pending_clicks.push((lx, ly));
            // ReleaseCapture synchronously sends WM_CAPTURECHANGED.
            if std::mem::take(&mut st.selecting_text) && unsafe { GetCapture() } == hwnd {
                unsafe { let _ = ReleaseCapture(); }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let point = st.screen_to_stage([lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32]);
            if st.contains_pixel(point[0], point[1]) {
                st.pending_wheel.push((point, delta));
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_TIMECHANGE => {
            st.clock_changed = true;
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_WTSSESSION_CHANGE => {
            st.clock_changed = true;
            st.session.notify(msg, wparam.0 as u32);
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_POWERBROADCAST => {
            st.clock_changed = true;
            st.session.notify(msg, wparam.0 as u32);
            LRESULT(1)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            st.pending_reposition = true;
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleState {
    HiddenIdle,
    CompactPlayback,
    ExpandedLiquidGlass,
    ObsidianIdle,
    Mixed,
}

impl SampleState {
    fn merge(self, previous: Option<Self>) -> Self {
        if previous.is_some_and(|state| state != self) { Self::Mixed } else { self }
    }
}

#[derive(Default)]
struct IdleClock {
    next: Option<Instant>,
    shown: Option<[u16; 4]>,
    time: String,
    date: String,
}

impl IdleClock {
    fn refresh(&mut self, now: Instant, local: windows_sys::Win32::Foundation::SYSTEMTIME) -> bool {
        use std::fmt::Write;
        let elapsed = u64::from(local.wSecond) * 1000 + u64::from(local.wMilliseconds);
        self.next = Some(now + Duration::from_millis(60_000u64.saturating_sub(elapsed).max(1)));
        let shown = [local.wHour, local.wMinute, local.wDay, local.wMonth];
        if self.shown == Some(shown) { return false; }
        self.shown = Some(shown);
        self.time.clear();
        self.date.clear();
        let _ = write!(self.time, "{:02}:{:02}", local.wHour, local.wMinute);
        let _ = write!(self.date, "{:02}/{:02}", local.wDay, local.wMonth);
        true
    }
}

fn media_motion(mode: IslandMode, tab: ExpandedTab, playing: bool, compact_covered: bool) -> bool {
    playing && ((mode == IslandMode::Compact && !compact_covered)
        || (mode == IslandMode::Expanded && tab == ExpandedTab::Media))
}

fn battery_needs_redraw(
    previous: &BatteryState,
    next: &BatteryState,
    quick_open: bool,
    panel: Option<ExpandedTab>,
) -> bool {
    let laptop_display_changed = previous.has_battery != next.has_battery
        || (next.has_battery && (previous.percent != next.percent || previous.charging != next.charging));
    (quick_open && laptop_display_changed)
        || match panel {
            Some(ExpandedTab::System) => previous != next,
            Some(ExpandedTab::AudioMixer) => previous.bluetooth != next.bluetooth,
            _ => false,
        }
}

struct AnimationTimer(windows_core::Owned<HANDLE>);

impl AnimationTimer {
    fn new() -> Option<Self> {
        // Keep the timer private to this overlay. Windows without high-resolution
        // timer support can continue using the ordinary message wait.
        unsafe {
            CreateWaitableTimerExW(
                None,
                windows_core::PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                SYNCHRONIZATION_SYNCHRONIZE.0 | TIMER_MODIFY_STATE.0,
            )
            .ok()
            .map(|timer| Self(windows_core::Owned::new(timer)))
        }
    }

    fn wait(&self, timeout: Duration, wait_ms: u32) -> bool {
        let handle = *self.0;
        let due_time = -(timeout.as_nanos().div_ceil(100) as i64);
        unsafe {
            if SetWaitableTimer(handle, &due_time, 0, None, None, false).is_err() {
                return false;
            }
            let wake = MsgWaitForMultipleObjectsEx(
                Some(&[handle]), wait_ms + 8, QS_ALLINPUT, MWMO_INPUTAVAILABLE,
            );
            if wake != WAIT_OBJECT_0 {
                // A message can wake the overlay before the timer fires. Avoid
                // carrying an armed timer into a later idle or parked frame.
                let _ = CancelWaitableTimer(handle);
            }
            wake != WAIT_FAILED
        }
    }
}

#[derive(Default)]
struct FrameState {
    last_present: Option<Instant>,
    retry_after: Option<Instant>,
    misses: u8,
    failed: bool,
    visible: Option<bool>,
    moving: bool,
}

impl FrameState {
    fn message_wait(&self, moving: bool, in_stage: bool, elapsed: Duration, now: Instant) -> (Duration, bool) {
        // Backpressure starts when the submission failed, not at frame start.
        // Wake for input immediately and poll providers at least every 32 ms.
        if let Some(deadline) = self.retry_after {
            (deadline.saturating_duration_since(now).min(Duration::from_millis(32)), false)
        } else if moving {
            (Duration::from_millis(8).saturating_sub(elapsed), true)
        } else {
            (Duration::from_millis(if in_stage { 12 } else { 32 }), false)
        }
    }

    fn ready(&self, now: Instant) -> bool {
        self.retry_after.is_none_or(|deadline| now >= deadline)
    }

    fn defer(&mut self, now: Instant, failed: bool) {
        self.misses = self.misses.saturating_add(1);
        let delay = if failed {
            match self.misses {
                1..=3 => 500,
                4..=6 => 2_000,
                _ => 10_000,
            }
        } else {
            match self.misses {
                1..=3 => 8,
                4..=6 => 32,
                7..=9 => 100,
                _ => 500,
            }
        };
        self.retry_after = Some(now + Duration::from_millis(delay));
        self.failed = failed;
    }

    fn needs_render(&self, visible: bool, dirty: bool, moving: bool) -> bool {
        // Clear once on hide and present the final settled position after motion.
        self.retry_after.is_some() || self.visible != Some(visible) || (visible && (dirty || moving || self.moving))
    }

    const ORB_PERIOD: Duration = Duration::from_millis(34);

    fn orb_pulse_due(&self, now: Instant) -> bool {
        self.last_present.is_none_or(|last| now.duration_since(last) >= Self::ORB_PERIOD)
    }

    fn orb_pulse_wait_ms(&self, now: Instant) -> u32 {
        let remaining = self.last_present.map_or(Duration::ZERO, |last| {
            Self::ORB_PERIOD.saturating_sub(now.duration_since(last))
        });
        remaining.as_micros().div_ceil(1000) as u32
    }

    fn presented_at(&mut self, now: Instant, visible: bool, moving: bool) {
        self.last_present = Some(now);
        self.retry_after = None;
        self.misses = 0;
        self.failed = false;
        self.visible = Some(visible);
        self.moving = moving;
    }
}

fn start_shelf_export(origin: [f32; 2], cursor_while_held: Option<[f32; 2]>, released: bool) -> bool {
    !released && cursor_while_held.is_some_and(|[x, y]| (x - origin[0]).hypot(y - origin[1]) >= 5.0)
}

fn quick_move_key(id: Option<HitZoneId>, key: u16) -> Option<(island_core::quick::Tool, i8)> {
    let Some(HitZoneId::QuickPin(tool)) = id else { return None };
    match key {
        key if key == VK_UP.0 => Some((tool, -1)),
        key if key == VK_DOWN.0 => Some((tool, 1)),
        _ => None,
    }
}

fn edit_quick_tools(
    config: &mut Config,
    edits: impl IntoIterator<Item = (island_core::quick::Tool, i8)>,
    messages: &mut island_core::feedback::Feedback,
) -> bool {
    let previous = config.quick_tools.clone();
    for (tool, delta) in edits {
        config.edit_quick_tool(tool, delta);
    }
    if config.quick_tools == previous {
        return false;
    }
    if config.save().is_err() {
        config.quick_tools = previous;
        messages.push(ToastState {
            error: true, title: ToastText::Key("quick_bar"), body: ToastText::Key("quick_save_error"),
            remaining_sec: 3.,
        });
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum WheelTarget {
    #[default]
    None,
    Master,
    App(u32),
    Brightness,
    Tool(ToolsSubTab),
}

#[derive(Default)]
struct Wheel {
    target: WheelTarget,
    remainder: i32,
}

impl Wheel {
    fn steps(&mut self, target: WheelTarget, delta: i16) -> i32 {
        // A partial touchpad gesture must not carry across controls or processes.
        if target != self.target {
            self.remainder = 0;
            self.target = target;
        }
        self.remainder += i32::from(delta);
        let steps = self.remainder / 120;
        self.remainder %= 120;
        steps
    }
}

fn mixer_key(id: Option<HitZoneId>, key: u16) -> Option<(WheelTarget, i16)> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT};
    let direction = if key == VK_LEFT.0 || key == VK_DOWN.0 { -1 }
        else if key == VK_RIGHT.0 || key == VK_UP.0 { 1 }
        else { return None };
    let target = match id? {
        HitZoneId::MasterVolumeBar => WheelTarget::Master,
        HitZoneId::BrightnessBar => WheelTarget::Brightness,
        HitZoneId::AppVolumeBar(pid) => WheelTarget::App(pid),
        _ => return None,
    };
    Some((target, direction))
}

fn reconcile_sessions(
    audio: &mut AudioState,
    current_route: u64,
    incoming_route: u64,
    mut snapshot: AudioState,
    drag: Option<SliderDrag>,
) -> bool {
    if current_route == 0 || incoming_route != current_route {
        return false;
    }
    if let Some(drag) = drag {
        drag.preserve_app_level(audio, &mut snapshot);
    }
    if audio.sessions == snapshot.sessions {
        return false;
    }
    // Master and spectrum events arrive independently and can be newer.
    audio.sessions = snapshot.sessions;
    true
}

fn audio_control_ready(current: u64, presented: u64, switching: bool) -> bool {
    current != 0 && current == presented && !switching
}

fn edge_wheel(edge: Option<Edge>) -> WheelTarget {
    match edge {
        Some(Edge::Brightness) => WheelTarget::Brightness,
        Some(Edge::Hardware) => WheelTarget::None,
        Some(Edge::Volume) | None => WheelTarget::Master,
    }
}

fn wheel_target(mode: IslandMode, tab: ExpandedTab, tool: ToolsSubTab, zones: &[HitZone], [x,y]: [f32;2]) -> WheelTarget {
    if mode != IslandMode::Expanded { return WheelTarget::Master; }
    match tab {
        ExpandedTab::Tools => WheelTarget::Tool(tool),
        ExpandedTab::Media => WheelTarget::Master,
        ExpandedTab::AudioMixer => match zones.iter().rev().find(|z| z.contains(x,y)).map(|z| z.id) {
            Some(HitZoneId::BrightnessBar) => WheelTarget::Brightness,
            Some(HitZoneId::AppVolumeBar(pid) | HitZoneId::AppMute(pid)) => WheelTarget::App(pid),
            Some(HitZoneId::MasterVolumeBar | HitZoneId::MasterMute) => WheelTarget::Master,
            _ => WheelTarget::None,
        },
        _ => WheelTarget::None,
    }
}

#[derive(Clone, Copy)]
struct SliderDrag {
    zone: HitZone,
    last: Option<f32>,
}

impl SliderDrag {
    fn begin(zone: HitZone) -> Option<Self> {
        use HitZoneId::*;
        matches!(zone.id, MediaSeekBar | MasterVolumeBar | AppVolumeBar(_)
            | BrightnessBar | WidthBar | RefractionBar).then_some(Self { zone, last: None })
    }

    fn available(self, tab: ExpandedTab, settings: bool, audio: &AudioState) -> bool {
        use HitZoneId::*;
        match self.zone.id {
            MediaSeekBar => tab == ExpandedTab::Media,
            MasterVolumeBar | BrightnessBar => tab == ExpandedTab::AudioMixer,
            AppVolumeBar(pid) => tab == ExpandedTab::AudioMixer && audio.sessions.iter().any(|s| s.pid == pid),
            WidthBar | RefractionBar => tab == ExpandedTab::System && settings,
            _ => false,
        }
    }

    fn sample(&mut self, release: Option<(f32, f32)>, cursor: Option<f32>, motion: Option<(f32, f32)>) -> Option<f32> {
        let x = release.map(|p| p.0).or(cursor).or(motion.map(|p| p.0))?;
        let fraction = ((x - self.zone.left) / (self.zone.right - self.zone.left).max(1.)).clamp(0., 1.);
        if self.last == Some(fraction) { return None; }
        self.last = Some(fraction);
        Some(fraction)
    }

    fn preserve_app_level(self, current: &AudioState, snapshot: &mut AudioState) {
        if let (HitZoneId::AppVolumeBar(pid), Some(level)) = (self.zone.id, self.last)
            && let Some(index) = snapshot.sessions.iter().position(|s| s.pid == pid)
        {
            snapshot.sessions[index].volume = level;
            if let Some(row) = current.sessions.iter().position(|s| s.pid == pid) {
                let target = row.min(snapshot.sessions.len() - 1);
                if target != index {
                    let session = snapshot.sessions.remove(index);
                    snapshot.sessions.insert(target, session);
                }
            }
        }
    }

    fn master_readback(self, route: u64, can_adjust: bool) -> Option<IslandCommand> {
        // Reports are ignored while the pointer owns the thumb. Read again
        // after queued writes, even if the release sent no new level.
        (can_adjust && self.last.is_some() && self.zone.id == HitZoneId::MasterVolumeBar)
            .then_some(IslandCommand::ReadMasterVolume { route })
    }
}

// A wheel gesture can arrive before the slow monitor read. Keep its
// clamped effect, including direction changes at 0/100, without a queue.
#[derive(Default)]
struct EdgeBrightness {
    ticket: u64,
    entered: bool,
    pending: bool,
    offset: i32,
    low: i32,
    high: i32,
}

impl EdgeBrightness {
    fn ready(&self) -> bool { self.entered && !self.pending }

    fn refresh(&mut self, display: island_core::bus::BrightnessDisplay) -> IslandCommand {
        self.ticket = self.ticket.wrapping_add(1);
        IslandCommand::RefreshBrightness(self.ticket, display)
    }

    fn start(&mut self) -> bool {
        if self.entered { return false; }
        self.entered = true;
        self.pending = true;
        self.offset = 0;
        self.low = 0;
        self.high = 100;
        true
    }

    fn queue(&mut self, steps: i32) {
        let delta = steps * 5;
        self.low = (self.low + delta).clamp(0, 100);
        self.high = (self.high + delta).clamp(0, 100);
        self.offset = (self.offset + delta).clamp(-100, 100);
    }

    fn finish(&mut self, state: BrightnessState) -> Option<u8> {
        if !std::mem::take(&mut self.pending) || !state.supported { return None; }
        let level = (i32::from(state.level) + self.offset).clamp(self.low, self.high) as u8;
        (level != state.level).then_some(level)
    }

    fn leave(&mut self) {
        self.entered = false;
        self.pending = false;
    }
}

fn request_brightness(state: &mut BrightnessState, revision: &mut u64, level: u8) -> Option<IslandCommand> {
    if !state.supported || state.level == level { return None; }
    state.level = level;
    *revision += 1;
    Some(IslandCommand::SetBrightness(*revision, level))
}

fn update_volume_hud(
    now: Instant,
    last_change: &mut Option<Instant>,
    opacity: &mut Spring,
    fullscreen_hidden: bool,
    interrupted: bool,
) -> bool {
    let active = !interrupted && last_change.is_some_and(|last| {
        now.saturating_duration_since(last) < Duration::from_millis(1400)
    });
    if !active {
        *last_change = None;
    }
    let target = if active { 1. } else { 0. };
    // Parked windows skip animation. Never carry a frozen HUD across an
    // unlock or fullscreen exit, including events drained while locked.
    if interrupted || fullscreen_hidden {
        opacity.snap(target);
    } else {
        opacity.set_target(target);
    }
    active
}

fn changed_click_action(previous: HitZoneId, next: HitZoneId) -> bool {
    use HitZoneId::*;
    matches!((previous, next),
        (Quick(_), _)
        | (CameraRecover, _)
        | (CameraStart, CameraShutter | CameraPermissions)
        | (CameraShutter | CameraCopy, CameraCopyImage)
        | (CameraSave, CameraOpen)
        | (CameraOpen, CameraSave))
}

fn repeated_click(
    elapsed: Duration,
    saved: [f32; 2],
    pressed: [f32; 2],
    scale: f32,
    delay_ms: u32,
    bounds: [i32; 2],
) -> bool {
    elapsed <= Duration::from_millis(delay_ms.into())
        && (0..2).all(|axis| {
            (saved[axis] - pressed[axis]).abs() * scale * 2. <= bounds[axis] as f32
        })
}

fn accept_release(pressed: Option<HitZoneId>, released: HitZoneId) -> bool {
    use HitZoneId::*;
    // A drag ending on another row, an action button, or a replacement
    // notification must never perform the action under the release point.
    let paired = |id| matches!(id, TabMedia | TabTools | TabMixer | TabAgents | TabSystem | CollapseButton
        | ToolsSubShelf | ToolsSubClips | ToolsSubNotes | ToolsSubFocus | TriggerOcr
        | PomodoroPreset(_) | PomodoroAdjust(_) | PomodoroToggle | PomodoroReset
        | BrightnessBar | MasterVolumeBar | MasterMute | AppMute(_) | AppVolumeBar(_)
        | Settings(_) | ToggleShape | ToggleMaterial | ToggleLiveCapture | ToggleVinyl | ToggleAutoHide
        | ToggleStartup | Hardware | HardwareNext | Theme(_) | FollowCursor | CycleLanguage
        | PaletteShortcut | OcrShortcut | CheckUpdates | SkipUpdate | DeferUpdate
        | Quick(_) | QuickDrag(_) | QuickPin(_) | ChooseOutput(..) | NextOutputs | NextAudioApps | ShelfRow(_) | ShelfRemove(_) | ShelfOpen(_) | ShelfCopyFile(_)
        | ShelfClear | ShelfAddFile | ShelfRemember | ShelfCopyPaths | ShelfOpenFolder | ShelfZip | ShelfImage(_) | ClipCopy(_) | ClipQr(_) | ShelfQr | CloseQr
        | OpenNotification(_) | DismissNotification(_) | ToolsCamera | CameraStart | CameraPermissions
        | CameraFilter(_) | CameraRecover | CameraShutter | CameraSave | CameraCopyImage | CameraCopy | CameraOpen);
    matches!((pressed,released),(Some(QuickDrag(_)),QuickDrag(_)))
        || pressed == Some(released) || !(pressed.is_some_and(paired) || paired(released))
}

#[cfg(test)]
mod edge_tests;

#[cfg(test)]
mod frame_tests {
    #[test]
    fn editor_keys_preserve_composition_and_repeat_only_navigation() {
        use super::{editor_key, KeyAction, VK_DOWN, VK_UP, VK_ESCAPE, VK_RETURN};
        let mut keys = Vec::new();
        for vk in [VK_RETURN, VK_ESCAPE, VK_UP, VK_DOWN] {
            assert!(!editor_key(&mut keys, vk.0, 0, true));
            assert!(editor_key(&mut keys, vk.0, 0, false));
            assert!(editor_key(&mut keys, vk.0, 1 << 30, false));
        }
        use KeyAction::*;
        assert!(matches!(keys.as_slice(), [Enter, Escape, Up, Up, Down, Down]));
    }

    #[test]
    fn double_click_on_shortcut_does_not_activate_destination_controls() {
        use super::{accept_release, changed_click_action, repeated_click, Duration, HitZoneId::*};
        use island_core::quick::Tool;
        for (tool, next) in [
            (Tool::Clipboard, ToolsCamera),
            (Tool::Camera, ToolsSubFocus),
            (Tool::Audio, ChooseOutput(0, 0)),
            (Tool::Audio, MasterVolumeBar),
            (Tool::Settings, Hardware),
        ] {
            let previous = Quick(tool);
            assert!(changed_click_action(previous, next));
            assert!(!accept_release(Some(previous), next));
            for scale in [1., 1.25, 1.5, 2.] {
                let blocked = |ms, dx| repeated_click(Duration::from_millis(ms),
                    [380., 59.], [380. + dx / scale, 59.], scale, 500, [4, 4]);
                assert!(blocked(180, 1.));
                assert!(!blocked(180, 4.));
                assert!(!blocked(501, 0.));
            }
        }
        assert!(!accept_release(Some(ClipCopy(42)), ClipCopy(43)));
        assert!(!accept_release(None, ClipCopy(42)));
        assert!(accept_release(Some(ClipCopy(42)), ClipCopy(42)));
    }

    #[test]
    fn diagonal_quick_access_does_not_enlarge_the_presented_hit_mask() {
        use super::{Duration, Instant, Spring, TabGuard, WindowBridgeState};
        use island_core::quick::{Hover, Tool};
        let target = island_core::quick::row_width(&Tool::DEFAULTS);
        for dpi in [1.0_f32, 1.25, 1.5, 2.] {
            for notch in [false, true] {
                for playing in [false, true] {
                    for (side, travel_ms) in [(-1., 25), (1., 25), (-1., 55), (1., 55)] {
                        let mut bridge = WindowBridgeState::new(dpi, 0, 0);
                        bridge.hit_visible = true;
                        bridge.layout.notch_blend = if notch { 1. } else { 0. };
                        bridge.layout.top_y = if notch { 0. } else { 4. };
                        let cx = bridge.layout.center_x;
                        let top = bridge.layout.top_y;
                        let mut width = Spring::new(match (playing, notch) {
                            (true, true) => 222., (true, false) => 204.,
                            (false, true) => 148., (false, false) => 136.,
                        }, 340., 27.);
                        let mut height = Spring::apple_open(if notch { 30. } else { 28. } + if playing { 2. } else { 0. });
                        let mut bar = Hover::default();
                        let now = Instant::now();
                        let mut guard = TabGuard::new();
                        let anchor = [cx + side * 50., top + 16.];
                        assert!(!bar.update(now, true, Some(anchor), false));
                        assert!(bar.update(now + Duration::from_millis(280), true, Some(anchor), false));
                        island_core::quick::open_row(&mut width, &mut height, target);
                        let mut outside = false;
                        for frame in 0..=30 {
                            let dt = 1. / 120.;
                            let t = frame as f32 * dt;
                            let p = (t * 1000. / travel_ms as f32).min(1.);
                            let end = if side > 0. { 164. } else { 128. };
                            let x = ((cx + side * (50. + (end - 50.) * p)) * dpi).round() / dpi;
                            let y = ((top + 16. + 43. * p) * dpi).round() / dpi;
                            bridge.layout.width = width.value;
                            bridge.layout.height = height.value;
                            let inside = bridge.contains_pixel(x, y);
                            outside |= !inside;
                            let protect = bar.approaching_row(inside, x - cx, y - top, target);
                            let dodge = guard.step(t, x, y, cx, width.value / 2., inside,
                                protect, true, true, false, false);
                            assert!(!dodge, "{dpi} {notch} {playing} {side} {frame}");
                            assert!(bar.update(now + Duration::from_millis(280) + Duration::from_secs_f32(t),
                                true, inside.then_some([x, y]), false));
                            if frame == 30 { assert!(inside); }
                            width.step(dt);
                            height.step(dt);
                        }
                        // A 55 ms path can now stay inside as the bar grows.
                        // The faster path must exercise the outside grace period.
                        if travel_ms == 25 { assert!(outside); }
                    }
                }
            }
        }
    }

    #[test]
    fn volume_hold_restarts_timeout_and_leaves_no_frozen_fullscreen_hud() {
        use super::{Duration, Instant, Spring, update_volume_hud};
        let start = Instant::now();
        let mut opacity = Spring::morph(0.);
        let mut last = None;
        for i in 0..128 {
            let now = start + Duration::from_millis(i * 40);
            last = Some(now);
            assert!(update_volume_hud(now, &mut last, &mut opacity, true, false));
            assert_eq!(opacity.value, 1.);
        }
        let end = last.unwrap() + Duration::from_millis(1400);
        assert!(update_volume_hud(end - Duration::from_millis(1), &mut last, &mut opacity, true, false));
        assert!(!update_volume_hud(end, &mut last, &mut opacity, true, false));
        assert!(!update_volume_hud(end, &mut last, &mut opacity, false, false));
        assert_eq!((opacity.value, opacity.target, opacity.velocity), (0., 0., 0.));
    }

    #[test]
    fn interrupted_volume_feedback_is_discarded_but_normal_fades_are_preserved() {
        use super::{Duration, Instant, Spring, update_volume_hud};
        let now = Instant::now();
        let mut last = Some(now);
        let mut opacity = Spring::morph(1.);
        assert!(!update_volume_hud(now, &mut last, &mut opacity, false, true));
        assert_eq!(last, None);
        assert_eq!(opacity.value, 0.);
        assert!(!update_volume_hud(now, &mut last, &mut opacity, false, false));
        last = Some(now);
        assert!(update_volume_hud(now, &mut last, &mut opacity, false, false));
        opacity.step(0.04);
        assert!(opacity.value > 0.);
        assert!(!update_volume_hud(now + Duration::from_secs(2), &mut last, &mut opacity, false, false));
        assert!(opacity.value > 0.);
        assert_eq!(opacity.target, 0.);
    }

    #[test]
    fn double_click_does_not_trigger_replacement_photo_action() {
        use super::{accept_release, repeated_click, Duration, HitZoneId::*};
        for scale in [1., 1.25, 1.5, 2.] {
            let repeated = |ms, dx, dy| repeated_click(Duration::from_millis(ms),
                [100., 80.], [100. + dx / scale, 80. + dy / scale], scale, 500, [4, 6]);
            assert!(repeated(150, 1., 2.));
            assert!(!repeated(501, 0., 0.));
            assert!(!repeated(100, 3., 0.));
            assert!(!repeated(100, 0., 4.));
        }
        for (first, second) in [(CameraStart, CameraShutter), (CameraStart, CameraPermissions),
            (CameraShutter, CameraCopyImage), (CameraSave, CameraOpen),
            (CameraOpen, CameraSave), (CameraCopy, CameraCopyImage)] {
            assert!(super::changed_click_action(first, second));
            assert!(!super::changed_click_action(first, first));
            assert!(!accept_release(None, second));
            assert!(!accept_release(Some(first), second));
            assert!(accept_release(Some(second), second));
        }
        assert!(!super::changed_click_action(CameraShutter, CameraSave));
        assert!(!accept_release(Some(CameraSave), CameraOpen));
        assert!(accept_release(Some(CameraOpen), CameraOpen));
    }

    #[test]
    fn arrow_keys_only_adjust_focused_mixer_sliders() {
        use super::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT};
        for (id, target) in [(HitZoneId::MasterVolumeBar, WheelTarget::Master),
            (HitZoneId::BrightnessBar, WheelTarget::Brightness),
            (HitZoneId::AppVolumeBar(42), WheelTarget::App(42))]
        {
            for key in [VK_LEFT, VK_DOWN] { assert_eq!(mixer_key(Some(id), key.0), Some((target, -1))); }
            for key in [VK_RIGHT, VK_UP] { assert_eq!(mixer_key(Some(id), key.0), Some((target, 1))); }
            assert_eq!(mixer_key(Some(id), VK_RETURN.0), None);
        }
        assert_eq!(mixer_key(None, VK_RIGHT.0), None);
        assert_eq!(mixer_key(Some(HitZoneId::MasterMute), VK_UP.0), None);
    }

    #[test]
    fn quick_pin_arrows_move_the_focused_tool_without_toggling_it() {
        use super::{quick_move_key, Config, HitZoneId, VK_DOWN, VK_RETURN, VK_UP};
        use island_core::quick::Tool;
        let mut config = Config {
            quick_tools: vec![Tool::Hardware, Tool::Camera, Tool::Clipboard],
            ..Config::default()
        };
        let focus = Some(HitZoneId::QuickPin(Tool::Camera));
        for (key, order) in [
            (VK_UP, [Tool::Camera, Tool::Hardware, Tool::Clipboard]),
            (VK_UP, [Tool::Camera, Tool::Hardware, Tool::Clipboard]),
            (VK_DOWN, [Tool::Hardware, Tool::Camera, Tool::Clipboard]),
        ] {
            let (tool, step) = quick_move_key(focus, key.0).unwrap();
            config.edit_quick_tool(tool, step);
            assert_eq!(config.quick_tools, order);
        }
        assert!(quick_move_key(focus, VK_RETURN.0).is_none());
        assert!(quick_move_key(Some(HitZoneId::TabSystem), VK_UP.0).is_none());
        let (tool, step) = quick_move_key(Some(HitZoneId::QuickPin(Tool::Audio)), VK_DOWN.0).unwrap();
        config.edit_quick_tool(tool, step);
        assert_eq!(config.quick_tools, [Tool::Hardware, Tool::Camera, Tool::Clipboard]);
    }

    #[test]
    fn brightness_wheel_waits_for_current_level_and_cancels_on_exit() {
        use super::*;
        let mut edge = EdgeBrightness::default();
        let display = island_core::bus::BrightnessDisplay { handle: 1, name: "Test".into(), only_display: true };
        for initial in 0..=100 {
            for gesture in [&[1, 1, -1][..], &[-3, 2], &[22, -1], &[-23, 1]] {
                let br = BrightnessState { supported: true, level: initial };
                let old = edge.ticket;
                assert!(edge.start());
                let _ = edge.refresh(display.clone());
                assert_ne!(old, edge.ticket);
                let mut expected = i32::from(initial);
                for &steps in gesture {
                    edge.queue(steps);
                    expected = (expected + steps * 5).clamp(0, 100);
                    assert!(!edge.start());
                }
                assert_eq!(edge.finish(br).unwrap_or(initial), expected as u8);
                assert!(edge.ready());
                assert_eq!(edge.finish(br), None);
                edge.leave();
            }
        }
        edge.start();
        edge.queue(-1);
        assert_eq!(edge.finish(BrightnessState::default()), None);
        edge.leave();
        edge.start();
        edge.queue(1);
        edge.leave();
        assert_eq!(edge.finish(BrightnessState { supported: true, level: 25 }), None);
    }

    #[test]
    fn wheel_follows_edges_even_before_the_next_frame() {
        use super::{edge_wheel, Edge::*, WheelTarget};
        assert_eq!(edge_wheel(Some(Brightness)), WheelTarget::Brightness);
        assert_eq!(edge_wheel(Some(Volume)), WheelTarget::Master);
        assert_eq!(edge_wheel(Some(Hardware)), WheelTarget::None);
        assert_eq!(edge_wheel(None), WheelTarget::Master);
    }

    #[test]
    fn wheel_targets_the_slider_under_the_pointer() {
        use super::*;
        let zones = [HitZoneId::MasterVolumeBar, HitZoneId::BrightnessBar, HitZoneId::AppVolumeBar(42)]
            .into_iter().enumerate().map(|(i,id)| HitZone {
                id, left: 100., right: 300., top: i as f32 * 24., bottom: i as f32 * 24. + 18.,
            }).collect::<Vec<_>>();
        let target = |tab, y| wheel_target(IslandMode::Expanded, tab, ToolsSubTab::Notes, &zones, [120., y]);
        assert_eq!(target(ExpandedTab::AudioMixer, 9.), WheelTarget::Master);
        assert_eq!(target(ExpandedTab::AudioMixer, 33.), WheelTarget::Brightness);
        assert_eq!(target(ExpandedTab::AudioMixer, 57.), WheelTarget::App(42));
        assert_eq!(target(ExpandedTab::AudioMixer, 44.), WheelTarget::None);
        assert_eq!(target(ExpandedTab::System, 9.), WheelTarget::None);
        assert_eq!(target(ExpandedTab::Tools, 9.), WheelTarget::Tool(ToolsSubTab::Notes));
        assert_eq!(wheel_target(IslandMode::Compact, ExpandedTab::System, ToolsSubTab::Notes,
            &zones, [120.,33.]), WheelTarget::Master);
        let mut wheel = Wheel::default();
        assert_eq!(wheel.steps(WheelTarget::Master, 90), 0);
        assert_eq!(wheel.steps(WheelTarget::Brightness, 30), 0);
        assert_eq!(wheel.steps(WheelTarget::Brightness, 90), 1);
        assert_eq!(wheel.steps(WheelTarget::App(1), -90), 0);
        assert_eq!(wheel.steps(WheelTarget::App(2), -30), 0);
        assert_eq!(wheel.steps(WheelTarget::App(2), -210), -2);
    }

    #[test]
    fn dragging_off_a_slider_or_tab_does_not_trigger_another_control() {
        use super::{accept_release, HitZoneId::*};
        let targets = [MasterVolumeBar, BrightnessBar, AppVolumeBar(1), AppVolumeBar(2),
            MasterMute, TabMedia, TabTools, TabSystem, TabMixer, TabAgents, CollapseButton,
            ToolsSubNotes, ToolsSubShelf, ToolsSubClips, ToolsSubFocus, ToolsCamera, TriggerOcr];
        for down in targets {
            for up in targets {
                assert_eq!(accept_release(Some(down), up), down == up);
            }
        }
    }

    #[test]
    fn unchanged_mixer_polls_do_not_request_frames_or_restore_stale_rows() {
        use super::*;
        let mut audio = AudioState { master_volume: 0.63, ..Default::default() };
        let mut snapshot = AudioState::default();
        snapshot.sessions.push(island_core::AppAudioSession {
            pid: 4, name: "Player".into(), volume: 0.5, muted: false,
        });
        let mut frames = FrameState::default();
        assert!(reconcile_sessions(&mut audio, 2, 2, snapshot.clone(), None));
        frames.presented_at(Instant::now(), true, false);
        let original = audio.sessions.as_ptr();
        for _ in 0..150 {
            let changed = reconcile_sessions(&mut audio, 2, 2, snapshot.clone(), None);
            assert!(!frames.needs_render(true, changed, false));
        }
        assert_eq!(audio.sessions.as_ptr(), original);
        assert!(!reconcile_sessions(&mut audio, 2, 1, AudioState::default(), None));
        assert_eq!(audio.sessions.len(), 1);
        for change in 0..5 {
            match change {
                0 => snapshot.sessions[0].volume = 0.73,
                1 => snapshot.sessions[0].muted = true,
                2 => snapshot.sessions[0].name = "Browser".into(),
                3 => snapshot.sessions[0].pid = 5,
                _ => snapshot.sessions.clear(),
            }
            let changed = reconcile_sessions(&mut audio, 2, 2, snapshot.clone(), None);
            assert!(frames.needs_render(true, changed, false));
        }
        assert_eq!(audio.master_volume, 0.63);
        assert!(audio.sessions.is_empty());
    }

    #[test]
    fn audio_controls_wait_for_the_new_output_frame() {
        use super::audio_control_ready;
        assert!(!audio_control_ready(0, 0, false));
        assert!(audio_control_ready(1, 1, false));
        assert!(!audio_control_ready(1, 1, true));
        assert!(!audio_control_ready(0, 1, false));
        assert!(!audio_control_ready(2, 1, false));
        assert!(audio_control_ready(2, 2, false));
    }

    #[test]
    fn slider_stays_on_pressed_pid_and_uses_actual_release_even_across_rows() {
        use super::*;
        use island_core::AppAudioSession;
        let zone = HitZone { id: HitZoneId::AppVolumeBar(42), left: 100., right: 300., top: 80., bottom: 98. };
        let mut drag = SliderDrag::begin(zone).unwrap();
        assert!(SliderDrag::begin(HitZone { id: HitZoneId::MasterMute, ..zone }).is_none());
        let mut audio = AudioState::default();
        audio.sessions = [11, 42].into_iter().map(|pid| AppAudioSession {
            pid, name: "Microsoft Edge".into(), volume: 0.1, muted: false,
        }).collect();
        assert!(drag.available(ExpandedTab::AudioMixer, false, &audio));
        assert_eq!(drag.sample(None, None, Some((240., 90.))), Some(0.7));
        assert_eq!(drag.sample(None, Some(500.), None), Some(1.));
        assert_eq!(drag.sample(None, Some(501.), None), None);
        assert_eq!(drag.sample(None, Some(-1.), None), Some(0.));
        assert_eq!(drag.sample(Some((180., 40.)), Some(210.), Some((120., 90.))), Some(0.4));
        let mut incoming = audio.clone();
        incoming.sessions.reverse();
        drag.preserve_app_level(&audio, &mut incoming);
        audio = incoming;
        assert_eq!(audio.sessions[1].pid, 42);
        assert_eq!(audio.sessions[0].volume, 0.1);
        assert_eq!(audio.sessions[1].volume, 0.4);
        assert!(!drag.available(ExpandedTab::System, true, &audio));
        audio.sessions.pop();
        assert!(!drag.available(ExpandedTab::AudioMixer, false, &audio));
    }

    #[test]
    fn master_release_at_the_same_position_requests_a_read_without_writing_again() {
        use super::*;
        let zone = HitZone {
            id: HitZoneId::MasterVolumeBar, left: 100., right: 300., top: 80., bottom: 98.,
        };
        let mut drag = SliderDrag::begin(zone).unwrap();
        assert!(drag.master_readback(3, true).is_none());
        assert_eq!(drag.sample(None, Some(176.), None), Some(0.38));
        assert_eq!(drag.sample(Some((176., 90.)), None, None), None);
        assert!(matches!(drag.master_readback(3, true), Some(IslandCommand::ReadMasterVolume { route: 3 })));
        assert!(drag.master_readback(4, false).is_none());
    }

    #[test]
    fn brightness_drag_outside_stage_keeps_final_level_at_each_dpi() {
        use super::*;
        for dpi in [1., 1.25, 1.5, 2.] {
            let bridge = WindowBridgeState::new(dpi, -1920, -100);
            let mut drag = SliderDrag::begin(HitZone {
                id: HitZoneId::BrightnessBar, left: 200., right: 400., top: 60., bottom: 78.,
            }).unwrap();
            let mut state = BrightnessState { supported: true, level: 50 };
            let mut revision = 0;
            for (x, level) in [(380., 90), (20., 0), (900., 100), (304., 52)] {
                let stage = bridge.screen_to_stage([-1920 + (x * dpi) as i32, -200]);
                let value = drag.sample(None, Some(stage[0]), None).unwrap();
                assert_eq!((value * 100.).round() as u8, level);
                assert!(request_brightness(&mut state, &mut revision, level).is_some());
                assert!(drag.sample(None, Some(stage[0]), None).is_none());
            }
            assert!(drag.sample(Some((304., -100.)), None, None).is_none());
            assert_eq!((state.level, revision), (52, 4));
        }
    }

    #[test]
    fn brightness_drag_deduplicates_and_versions_reversals() {
        use super::*;
        let mut state = BrightnessState { supported: false, level: 40 };
        let mut revision = 0;
        assert!(request_brightness(&mut state, &mut revision, 95).is_none());
        assert_eq!((state.level, revision), (40, 0));
        state.supported = true;
        for (target, expected) in [(90, 1), (5, 2), (90, 3), (100, 4)] {
            assert!(matches!(request_brightness(&mut state, &mut revision, target),
                Some(IslandCommand::SetBrightness(id, level)) if id == expected && level == target));
            assert!(request_brightness(&mut state, &mut revision, target).is_none());
            assert_eq!(state.level, target);
        }
        assert_eq!(revision, 4);
    }

    #[test]
    #[ignore = "registers a hidden Windows session notification target"]
    fn native_session_messages_reach_overlay_without_locking_the_desktop() -> anyhow::Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::core::w;
        let mut bridge = Box::new(super::WindowBridgeState::new(1., 0, 0));
        unsafe {
            let hwnd = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP,
                0, 0, 1, 1, None, None, None, None)?;
            let registration = crate::session::Registration::new(hwnd);
            let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, super::wnd_proc as *const () as isize);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *bridge as *mut super::WindowBridgeState) as isize);
            let send = |msg, event: u32| SendMessageW(hwnd, msg, Some(WPARAM(event as usize)), Some(LPARAM(0)));
            send(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
            let locked = bridge.session.park(false, true);
            let result = send(WM_POWERBROADCAST, PBT_APMSUSPEND);
            send(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK);
            let suspended = bridge.session.park(false, true);
            send(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, previous);
            let registered = registration.is_some();
            drop(registration);
            DestroyWindow(hwnd)?;
            assert!(registered && locked && suspended);
            assert_eq!(result.0, 1);
            assert!(!bridge.session.inactive());
            assert!(bridge.session.take_interruption() && bridge.session.take_refresh());
        }
        Ok(())
    }

    #[test]
    #[ignore = "routes synthetic WM_NCHITTEST to an invisible Win32 window"]
    fn native_hit_test_uses_visible_pixels_and_only_probes_the_hidden_drop_strip() -> anyhow::Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::Win32::Foundation::{LPARAM, RECT};
        use windows::core::w;
        let mut bridge = Box::new(super::WindowBridgeState::new(1., 0, 0));
        unsafe {
            let hwnd = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP,
                -1750, -100, 1520, 680, None, None, None, None)?;
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)?;
            let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, super::wnd_proc as *const () as isize);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *bridge as *mut super::WindowBridgeState) as isize);
            let hit = |x: i32, y: i32| {
                let packed = (rect.left + x) as u16 as u32 | (((rect.top + y) as u16 as u32) << 16);
                SendMessageW(hwnd, WM_NCHITTEST, None, Some(LPARAM(packed as isize))).0
            };
            bridge.stage_left = rect.left;
            bridge.stage_top = rect.top;
            let scroll = |x: i32, y: i32| {
                let packed = (rect.left + x) as u16 as u32 | (((rect.top + y) as u16 as u32) << 16);
                let delta = windows::Win32::Foundation::WPARAM(((-120i16) as u16 as usize) << 16);
                SendMessageW(hwnd, WM_MOUSEWHEEL, Some(delta), Some(LPARAM(packed as isize)));
            };
            let mut mismatches = 0;
            for dpi in [1., 1.25, 1.5, 2.] {
                bridge.dpi_scale = dpi;
                let x = (380. * dpi) as i32;
                let y = (20. * dpi) as i32;
                bridge.hit_visible = false;
                mismatches += usize::from(hit(x, y) != HTTRANSPARENT as isize);
                bridge.probe_drop = true;
                mismatches += usize::from(hit(x, y) != HTCLIENT as isize);
                mismatches += usize::from(hit(x - (120. * dpi) as i32, y) != HTTRANSPARENT as isize);
                mismatches += usize::from(hit(x, (44. * dpi) as i32) != HTTRANSPARENT as isize);
                bridge.probe_drop = false;
                scroll(x, y);
                bridge.hit_visible = true;
                scroll(0, 0);
                scroll(x, y);
                assert_eq!(bridge.pending_wheel, [([380., 20.], -120)]);
                bridge.pending_wheel.clear();
                let original = bridge.layout;
                for (notch, width, height) in [(false,126.,26.), (false,194.,28.), (true,138.,28.), (true,212.,30.)] {
                    use super::{EdgeHover, WheelTarget, edge_wheel};
                    let top = if notch { 0. } else { 4. };
                    bridge.layout = super::PillLayout {
                        top_y: top, width, height, reach_x: 0., reach_y: 0.,
                        notch_blend: if notch { 1. } else { 0. },
                        corner_radius: if notch { 10. } else { height / 2. },
                        ..original
                    };
                    let cx = bridge.layout.center_x;
                    for (px, py, expected) in [
                        (cx - width / 2. + 10., top + height / 2., WheelTarget::Brightness),
                        (cx + width / 2. - 10., top + height / 2., WheelTarget::Master),
                        (cx, top + height - 3., WheelTarget::None),
                        (cx, top + height / 2., WheelTarget::Master),
                    ] {
                        scroll((px * dpi).round() as i32, (py * dpi).round() as i32);
                        let (point, delta) = bridge.pending_wheel.pop().expect("inside island");
                        assert_eq!(delta, -120);
                        assert_eq!(edge_wheel(EdgeHover::default().wheel_edge(&bridge.layout, point)), expected);
                    }
                }
                bridge.layout = original;
                // Deliver a complete drag in a single pump batch. The up
                // coordinate must win even when the last move was elsewhere.
                let send = |message, x: f32, y: f32| {
                    let packed = (x * dpi) as i16 as u16 as u32
                        | (((y * dpi) as i16 as u16 as u32) << 16);
                    SendMessageW(hwnd, message, None, Some(LPARAM(packed as isize)));
                };
                let zone = super::HitZone {
                    id: super::HitZoneId::BrightnessBar, left: 200., right: 400., top: 60., bottom: 78.,
                };
                send(WM_LBUTTONDOWN, 220., 68.);
                send(WM_MOUSEMOVE, 396., 68.);
                send(super::WM_MOUSELEAVE, 0., 0.);
                send(WM_LBUTTONUP, 304., -20.);
                let origin = bridge.press_origin.take().unwrap();
                assert!(zone.contains(origin.0, origin.1));
                assert_eq!(bridge.pending_clicks, [(304., -20.)]);
                let mut drag = super::SliderDrag::begin(zone).unwrap();
                assert_eq!(drag.sample(bridge.pending_clicks.pop(), None,
                    bridge.pending_drag_pos.take()), Some(0.52));
                assert!(!bridge.mouse_down);
                bridge.text_targets.push(super::HitZone { id: super::HitZoneId::NoteInput, ..zone });
                send(WM_LBUTTONDOWN, 220., 68.);
                send(super::WM_MOUSELEAVE, 0., 0.);
                assert!(bridge.mouse_down && super::GetCapture() == hwnd);
                send(WM_LBUTTONUP, 304., -20.);
                assert_ne!(super::GetCapture(), hwnd);
                assert_eq!(bridge.pending_clicks.pop(), Some((304., -20.)));
                send(WM_LBUTTONDOWN, 220., 68.);
                super::ReleaseCapture()?;
                assert!(!bridge.mouse_down && !bridge.selecting_text);
                assert!(bridge.press_origin.is_none() && bridge.pending_drag_pos.is_none());
                bridge.text_targets.clear();
                bridge.layout.reach_x = 2.;
                for notch in [0., 0.35, 1.] {
                    bridge.layout.notch_blend = notch;
                    for py in [0, 8, 10, 19, 28, 42, 55, 74] {
                        for px in x - 180..x + 180 {
                            let d = super::sdf_island((px as f32 + 0.5) / dpi, (py as f32 + 0.5) / dpi, &bridge.layout);
                            let expected = if d <= 0. { HTCLIENT as isize } else { HTTRANSPARENT as isize };
                            if d.abs() > 0.0001 { mismatches += usize::from(hit(px, py) != expected); }
                        }
                    }
                }
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, previous);
            DestroyWindow(hwnd)?;
            assert_eq!(mismatches, 0);
        }
        Ok(())
    }

    #[test]
    fn shelf_drag_uses_screen_position_even_outside_the_window() {
        use super::start_shelf_export;
        let stage = super::WindowBridgeState::new(1.5, -1920, -90);
        let origin = stage.screen_to_stage([-1890, -15]);
        assert_eq!(origin, [20., 50.]);
        assert!(!start_shelf_export(origin, Some([21., 54.]), false));
        assert!(start_shelf_export(origin, Some([17., 54.]), false));
        assert!(start_shelf_export(origin, Some([-430., 700.]), false));
        assert!(!start_shelf_export(origin, None, false));
        assert!(!start_shelf_export(origin, Some([-430., 700.]), true));
    }

    #[test]
    fn shelf_and_banner_clicks_require_matching_press_and_release() {
        use super::{accept_release, HitZoneId::*};
        for action in [ChooseOutput(0, 1), NextOutputs, NextAudioApps, ShelfRow(1), ShelfOpen(1), ShelfRemove(1), ShelfClear, ShelfZip,
                       OpenNotification(1), DismissNotification(1)] {
            assert!(accept_release(Some(action), action));
            assert!(!accept_release(None, action));
            assert!(!accept_release(Some(ShelfRow(2)), action));
            assert!(!accept_release(Some(action), TabTools));
        }
        assert!(!accept_release(Some(ChooseOutput(0, 1)), ChooseOutput(0, 2)));
        assert!(!accept_release(Some(OpenNotification(1)), OpenNotification(2)));
        use island_core::quick::Tool;
        assert!(accept_release(Some(QuickDrag(Tool::Hardware)),QuickDrag(Tool::Settings)));
        assert!(!accept_release(Some(QuickDrag(Tool::Hardware)),QuickPin(Tool::Settings)));
        assert!(!accept_release(Some(Quick(Tool::Audio)),Quick(Tool::Camera)));
        assert!(accept_release(Some(MasterVolumeBar), MasterVolumeBar));
    }

    #[test]
    fn only_background_reminders_for_the_exact_version_are_suppressed() {
        use super::offer_update;
        assert!(!offer_update(false, "v0.2.9", Some("v0.2.9"), None));
        assert!(!offer_update(false, "v0.2.9", None, Some("v0.2.9")));
        assert!(offer_update(false, "v0.2.10", Some("v0.2.9"), Some("v0.2.9")));
        assert!(offer_update(true, "v0.2.9", Some("v0.2.9"), Some("v0.2.9")));
    }

    use super::{FrameState, IslandMode, ExpandedTab, media_motion};

    #[test]
    fn precise_wait_is_reserved_for_active_frames_without_backpressure() {
        let mut frames = FrameState::default();
        let elapsed = Duration::from_micros(3750);
        let now = Instant::now();
        assert_eq!(frames.message_wait(true, true, elapsed, now), (Duration::from_micros(4250), true));
        assert_eq!(frames.message_wait(true, true, Duration::from_millis(9), now), (Duration::ZERO, true));
        assert_eq!(frames.message_wait(false, true, elapsed, now), (Duration::from_millis(12), false));
        assert_eq!(frames.message_wait(false, false, elapsed, now), (Duration::from_millis(32), false));
        frames.defer(now, false);
        assert_eq!(frames.message_wait(true, true, Duration::from_millis(9), now), (Duration::from_millis(8), false));
        assert_eq!(frames.message_wait(false, false, elapsed, now + elapsed), (Duration::from_micros(4250), false));
        for _ in 0..3 { frames.defer(now, false); }
        assert_eq!(frames.message_wait(true, true, elapsed, now), (Duration::from_millis(32), false));
    }

    #[test]
    fn extended_gpu_pressure_backs_off_and_resets_on_success() {
        let mut frames = FrameState::default();
        let mut now = Instant::now();
        for delay in [8,8,8,32,32,32,100,100,100,500,500] {
            frames.defer(now, false);
            now += Duration::from_millis(delay);
            assert!(!frames.ready(now - Duration::from_millis(1)));
            assert!(frames.ready(now));
        }
        frames.presented_at(std::time::Instant::now(), true, false);
        assert_eq!(frames.misses, 0);
        frames.defer(now, false);
        assert!(frames.ready(now + Duration::from_millis(8)));
    }

    #[test]
    fn a_transition_invalidates_the_whole_sample() {
        use super::SampleState::*;
        let stable = HiddenIdle.merge(None);
        assert_eq!(HiddenIdle.merge(Some(stable)), HiddenIdle);
        assert_eq!(ExpandedLiquidGlass.merge(Some(stable)), Mixed);
        assert_eq!(HiddenIdle.merge(Some(Mixed)), Mixed);
    }

    #[test]
    fn playback_only_animates_the_visible_player() {
        assert!(media_motion(IslandMode::Compact, ExpandedTab::Tools, true, false));
        assert!(!media_motion(IslandMode::Compact, ExpandedTab::Tools, true, true));
        assert!(media_motion(IslandMode::Expanded, ExpandedTab::Media, true, true));
        assert!(!media_motion(IslandMode::Expanded, ExpandedTab::Tools, true, false));
        assert!(!media_motion(IslandMode::Expanded, ExpandedTab::Media, false, false));
        assert!(!media_motion(IslandMode::Idle, ExpandedTab::Media, true, false));
    }

    use std::time::{Instant, Duration};

    #[test]
    fn shortcut_conflicts_preserve_the_working_key_and_recover_after_startup() {
        let mut cfg = island_core::Config::default();
        for palette in [true, false] {
            assert!(!super::switch_shortcut(&mut cfg, palette, |_| false, |_| panic!()));
            assert!(!cfg.alternate_palette && !cfg.alternate_ocr);
            let calls = std::cell::RefCell::new(Vec::new());
            assert!(!super::switch_shortcut(&mut cfg, palette, |alt| alt, |alt| {
                calls.borrow_mut().push(alt);
                alt
            }));
            assert_eq!(calls.into_inner(), [false, true]);
            assert!(!cfg.alternate_palette && !cfg.alternate_ocr);
            cfg.palette_unavailable = palette;
            cfg.ocr_unavailable = !palette;
            assert!(super::switch_shortcut(&mut cfg, palette, |alt| alt, |_| panic!()));
            assert_eq!((cfg.alternate_palette, cfg.alternate_ocr), (palette, !palette));
            assert!(!cfg.palette_unavailable && !cfg.ocr_unavailable);
            assert!(super::switch_shortcut(&mut cfg, palette, |alt| !alt, |alt| alt));
        }
    }

    #[test]
    fn idle_clock_rolls_over_at_the_minute_and_handles_manual_changes() {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        let mut clock = super::IdleClock::default();
        let now = Instant::now();
        let mut local = SYSTEMTIME {
            wHour: 23, wMinute: 59, wSecond: 59, wMilliseconds: 981,
            wDay: 31, wMonth: 12, ..Default::default()
        };
        assert!(clock.refresh(now, local));
        assert_eq!((&*clock.time, &*clock.date), ("23:59", "31/12"));
        let next = now + Duration::from_millis(19);
        assert_eq!(clock.next, Some(next));
        let buffers = (clock.time.as_ptr(), clock.date.as_ptr());
        local = SYSTEMTIME { wMonth: 1, wDay: 1, ..Default::default() };
        assert!(clock.refresh(next, local));
        assert_eq!((&*clock.time, &*clock.date), ("00:00", "01/01"));
        assert_eq!(clock.next, Some(next + Duration::from_secs(60)));
        local.wSecond = 23;
        assert!(!clock.refresh(next, local));
        assert_eq!(clock.next, Some(next + Duration::from_secs(37)));
        local.wHour = 8;
        assert!(clock.refresh(next, local));
        assert_eq!(clock.time, "08:00");
        assert_eq!((clock.time.as_ptr(), clock.date.as_ptr()), buffers);
    }

    #[test]
    fn static_notice_over_music_redraws_only_on_visible_changes() {
        use island_core::notification::Banner;
        let mut banner = Banner::default();
        let mut frames = FrameState::default();
        let now = Instant::now();
        let mut first = super::Notice::pillfer_update(super::UpdateNotice::Checking, String::new());
        first.id = 42;
        let mut second = first.clone();
        second.id = 43;
        banner.push(first.clone());
        let original = banner.display_key();
        frames.presented_at(now, true, false);
        banner.push(second);
        for _ in 0..360 {
            banner.tick(1. / 120., false);
            let moving = media_motion(IslandMode::Compact, ExpandedTab::Media, true, banner.active.is_some());
            assert!(!frames.needs_render(true, banner.display_key() != original, moving));
        }
        first.update = Some(super::UpdateNotice::Current);
        banner.push(first);
        let edited = banner.display_key();
        assert!(frames.needs_render(true, original != edited, false));
        banner.tick(5., true);
        assert_eq!(banner.display_key(), edited);
        banner.tick(4.1, false);
        assert_eq!(banner.active.as_ref().unwrap().id, 43);
        assert!(frames.needs_render(true, banner.display_key() != edited, false));
        banner.tick(4.1, false);
        assert!(banner.display_key().is_none());
        assert!(media_motion(IslandMode::Compact, ExpandedTab::Media, true, banner.active.is_some()));
    }

    #[test]
    fn retry_a_dropped_static_frame_without_spinning_or_losing_last_presentation() {
        let mut frames = FrameState::default();
        let now = Instant::now();
        frames.presented_at(std::time::Instant::now(), true, false);
        frames.defer(now, false);
        assert_eq!(frames.visible, Some(true));
        assert!(frames.needs_render(true, false, false));
        assert!(!frames.ready(now + Duration::from_millis(7)));
        assert!(frames.ready(now + Duration::from_millis(8)));
        frames.defer(now, true);
        assert!(!frames.ready(now + Duration::from_millis(499)));
        assert!(frames.ready(now + Duration::from_millis(500)));
        assert!(frames.needs_render(false, false, false));
        frames.presented_at(std::time::Instant::now(), false, false);
        assert!(!frames.needs_render(false, false, false));
        assert!(!frames.failed);
    }

    #[test]
    fn hide_clears_once_and_wake_redraws() {
        let mut frames = FrameState::default();
        assert!(frames.needs_render(true, false, false));
        frames.presented_at(std::time::Instant::now(), true, false);
        assert!(frames.needs_render(false, false, false));
        frames.presented_at(std::time::Instant::now(), false, true);
        assert!(!frames.needs_render(false, true, true));
        assert!(frames.needs_render(true, false, false));
    }

    #[test]
    fn settled_orb_pulse_does_not_force_continuous_rendering() {
        let mut frames = FrameState::default();
        let start = Instant::now();
        frames.presented_at(start, true, false);
        assert_eq!(frames.orb_pulse_wait_ms(start), 34);
        let mut redraws = 0;
        for ms in 1..=1000 {
            let now = start + Duration::from_millis(ms);
            let pulse = frames.orb_pulse_due(now);
            if frames.needs_render(true, pulse, false) {
                frames.presented_at(now, true, false);
                redraws += 1;
            }
        }
        assert_eq!(redraws, 29);
        let hidden = start + Duration::from_secs(1);
        frames.presented_at(hidden, false, false);
        assert!(!frames.needs_render(false, true, false));
        assert!(frames.needs_render(true, false, false));
    }

    #[test]
    fn battery_updates_only_redraw_the_views_that_show_them() {
        use super::battery_needs_redraw;
        use island_core::{BatteryState, BtDeviceBattery};
        let desktop = BatteryState::default();
        let laptop = BatteryState { has_battery: true, ..desktop.clone() };
        let wireless = BatteryState {
            bluetooth: vec![BtDeviceBattery {
                container: Some(1), name: "Headset".into(), percent: 80,
            }],
            ..laptop.clone()
        };
        let mut frames = FrameState::default();
        frames.presented_at(Instant::now(), true, false);
        for (previous, next) in [(&desktop, &laptop), (&laptop, &wireless), (&wireless, &desktop)] {
            let dirty = battery_needs_redraw(previous, next, false, None);
            assert!(!frames.needs_render(true, dirty, false));
            assert!(battery_needs_redraw(previous, next, false, Some(ExpandedTab::System)));
        }
        assert!(battery_needs_redraw(&desktop, &laptop, true, None));
        assert!(!battery_needs_redraw(&laptop, &wireless, true, None));
        assert!(!battery_needs_redraw(&desktop, &laptop, false, Some(ExpandedTab::AudioMixer)));
        assert!(battery_needs_redraw(&laptop, &wireless, false, Some(ExpandedTab::AudioMixer)));
        assert!(!battery_needs_redraw(&wireless, &wireless, false, Some(ExpandedTab::System)));
    }

    #[test]
    fn idle_waits_for_changes_and_motion_has_a_final_frame() {
        let mut frames = FrameState::default();
        frames.presented_at(std::time::Instant::now(), true, false);
        assert!(!frames.needs_render(true, false, false));
        assert!(frames.needs_render(true, true, false));
        assert!(frames.needs_render(true, false, true));
        frames.presented_at(std::time::Instant::now(), true, true);
        assert!(frames.needs_render(true, false, false));
        frames.presented_at(std::time::Instant::now(), true, false);
        assert!(!frames.needs_render(true, false, false));
    }
}
