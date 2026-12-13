use crate::monitors;
use crate::fullscreen::{ensure_topmost, is_foreground_fullscreen};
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
    PomodoroState, PrivacyState, STAGE_H, STAGE_W, ShapeMode, Spring, ToastState,
    ToolPage, ToolsSubTab, sdf_island,
};
use island_render::Renderer;
use island_render::ui_pass::UiSnapshot;
use std::os::windows::process::CommandExt;
use crate::drop_target;
use island_core::notification::Banner;
use island_providers::notifications::{Subscription, Update};
use island_core::shelf::{Shelf, SuctionAnimState};
use std::process::Command;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    HBRUSH,
    ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, UnregisterHotKey, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_MENU, VK_RETURN,
    VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, HDROP, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWL_EXSTYLE,
    GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HTCLIENT, HTTRANSPARENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, LoadCursorW, MA_ACTIVATE, MA_NOACTIVATE, MSG, PM_REMOVE,
    PeekMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOWNORMAL, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WM_CHAR,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST,
    WM_QUIT, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_core::{HSTRING, w};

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

struct WindowBridgeState {
    layout: PillLayout,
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
    over_interactive_widget: bool,
    pending_wheel_steps: i32,
    wheel_remainder: i32,
    pending_reposition: bool,
    keyboard_capture_active: bool,
    high_surrogate: Option<u16>,
    pending_keys: Vec<KeyAction>,
    pending_drops: Vec<String>,
    probe_drop: bool,
    press_origin: Option<(f32, f32)>,
    pending_hotkeys: Vec<i32>,
}

impl WindowBridgeState {
    fn new(dpi_scale: f32, stage_left: i32, stage_top: i32) -> Self {
        Self {
            layout: PillLayout::default(),
            dpi_scale,
            stage_left,
            stage_top,
            hovered: false,
            tracking_leave: false,
            cursor_xy: [STAGE_W * 0.5, 24.0],
            last_cursor_sample: (STAGE_W * 0.5, 24.0, Instant::now()),
            cursor_speed_px_s: 0.0,
            drag_vel_x: 0.0,
            pending_clicks: Vec::new(),
            pending_drag_pos: None,
            mouse_down: false,
            over_interactive_widget: false,
            pending_wheel_steps: 0,
            wheel_remainder: 0,
            pending_reposition: false,
            keyboard_capture_active: false,
            high_surrogate: None,
            pending_keys: Vec::new(),
            pending_drops: Vec::new(),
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
) -> Result<()> {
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
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID, MOD_ALT, VK_SPACE.0 as u32);
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_OCR_ID,
            MOD_CONTROL | MOD_SHIFT,
            b'O' as u32,
        );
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

    let mon_w = mon_rect.right - mon_rect.left;
    let mon_h = mon_rect.bottom - mon_rect.top;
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
    let mut tray = TrayController::new(&config, &locale, &displays)?;
    let mut active_drag_zone: Option<HitZone> = None;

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
    let mut notes = island_core::notes::Notes::load(Config::app_dir().join("notes.md"));
    let mut shelf_page = ToolPage::default();
    let mut clips_page = ToolPage::default();
    let mut media = MediaState::default();
    let mut audio = AudioState::default();
    let mut outputs = island_core::audio_output::OutputPanel::default();
    let mut mic_muted = None;
    let mut caffeine = island_providers::system::Caffeine::default();
    let mut privacy = PrivacyState::default();
    let mut battery = BatteryState::default();
    let mut brightness = BrightnessState::default();
    let mut agents = AgentState::default();
    let mut shelf = Shelf::restore(config.remember_shelf);
    let mut suction: Option<SuctionAnimState> = None;
    let mut shelf_changed = false;
    let mut persisted = config.remember_shelf;
    let mut shelf_drag: Option<(u64, f32, f32)> = None;
    let mut clips: Vec<ClipEntry> = Vec::new();
    let mut pomodoro = PomodoroState::new(config.pomodoro_minutes);
    let mut palette_index = PaletteIndex::build(&locale);
    let mut palette = PaletteState {
        query: String::new(),
        results: palette_index.search("", &locale),
        selected: 0,
    };
    let mut toast: Option<ToastState> = None;
    let mut copy_feedback = None;
    let mut pressed_zone = None;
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
    let mut banner = Banner::default();
    let mut subscription: Option<Subscription> = None;
    let mut start_listener = config.live_notifications.then_some(false);
    let welcome_until = Instant::now() + Duration::from_secs(4);
    let mut last_hover_at: Option<Instant> = None;
    let mut last_frame = Instant::now();
    let mut last_fs_check = Instant::now();
    let mut last_topmost = Instant::now();
    let mut last_vol_hud_at: Option<Instant> = None;
    let mut prev_lbutton_down = false;
    let mut is_parked = false;
    let mut frames = FrameState::default();
    let trace_frames = std::env::var_os("PILLFER_TRACE_FRAMES").is_some();
    let mut frame_sample = Instant::now();
    let mut presentations = 0u32;
    let mut activity = ProviderActivity::Idle;
    let mut update_activity = |next| {
        if activity != next {
            activity = next;
            let _ = cmd_tx.send(IslandCommand::SetActivity(next));
        }
    };
    let mut tab_guard = TabGuard::new();
    let mut last_fg_check = Instant::now() - Duration::from_secs(1);
    let mut window_under_top = false;

    tracing::info!("Pillfer overlay loop running (DPI scale: {dpi_scale:.2})");

    'main_loop: loop {
        // 1. Pump Win32 messages
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                break 'main_loop;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let mut dirty = bridge.pending_reposition
            || !bridge.pending_clicks.is_empty()
            || !bridge.pending_keys.is_empty()
            || !bridge.pending_hotkeys.is_empty()
            || bridge.pending_wheel_steps != 0
            || bridge.pending_drag_pos.is_some()
            || active_drag_zone.is_some();
        let mut refreshed_outputs = None;
        // 2. Drain provider events
        while let Ok(ev) = event_rx.try_recv() {
            dirty |= match &ev {
                IslandEvent::SpectrumUpdated(_) => media.playing,
                IslandEvent::AudioSessionsUpdated(_) => {
                    mode == IslandMode::Expanded && tab == ExpandedTab::AudioMixer
                }
                IslandEvent::ClipboardUpdated(_) | IslandEvent::BrightnessUpdated(_) => {
                    mode == IslandMode::Expanded
                }
                _ => true,
            };
            match ev {
                IslandEvent::MediaUpdated(m) => {
                    media = m;
                }
                IslandEvent::SpectrumUpdated(spec) => {
                    audio.spectrum = spec;
                }
                IslandEvent::MasterAudioUpdated { volume, muted } => {
                    audio.master_volume = volume;
                    audio.master_muted = muted;
                }
                IslandEvent::AudioSessionsUpdated(a) => {
                    let prev_spec = audio.spectrum;
                    audio = a;
                    audio.spectrum = prev_spec;
                }
                IslandEvent::OutputsUpdated(devices) => refreshed_outputs = Some(devices),
                IslandEvent::OutputSwitched(result) => {
                    outputs.switching = false;
                    let ok = result.is_ok();
                    let body = result.unwrap_or_else(|_| locale.t("audio_retry").into());
                    let title = locale.t(if ok { "audio_changed" } else { "audio_failed" });
                    let until_sec = start_instant.elapsed().as_secs_f32() + 2.6;
                    outputs.feedback = Some((ok, format!("{title} · {body}"), until_sec));
                    toast = Some(ToastState { title: title.into(), body, until_sec });
                }
                IslandEvent::MicUpdated { muted, feedback } => {
                    mic_muted = muted;
                    if feedback {
                        let key = match muted {
                            Some(true) => "mic_muted",
                            Some(false) => "mic_on",
                            None => "mic_error",
                        };
                        toast = Some(ToastState {
                            title: locale.t(key).into(),
                            body: locale.t("default_mic").into(),
                            until_sec: start_instant.elapsed().as_secs_f32() + 2.0,
                        });
                    }
                }
                IslandEvent::PrivacyUpdated(p) => {
                    privacy = p;
                }
                IslandEvent::BatteryUpdated(b) => {
                    battery = b;
                }
                IslandEvent::BrightnessUpdated(br) => {
                    brightness = br;
                }
                IslandEvent::ClipboardUpdated(c) => {
                    clips = c;
                    clips_page = ToolPage::default();
                }
                IslandEvent::ClipboardWritten(ok) => {
                    let now = start_instant.elapsed().as_secs_f32();
                    copy_feedback = Some((ok, now + 1.8));
                    toast = Some(ToastState {
                        title: locale.t(if ok { "copied" } else { "copy_error" }).into(),
                        body: locale.t(if ok { "paste_hint" } else { "retry" }).into(),
                        until_sec: now + 1.8,
                    });
                }
                IslandEvent::OcrCompleted(_txt) => {}
                IslandEvent::Toast { title, body } => {
                    toast = Some(ToastState {
                        title,
                        body,
                        until_sec: start_instant.elapsed().as_secs_f32() + 3.0,
                    });
                }
                IslandEvent::AgentsUpdated(s) => {
                    agents.sessions = s;
                }
                IslandEvent::PermissionRequested(perm) => {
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

        // 2b. Handle OCR region results, dropped files, picked files & global hotkeys
        while let Ok((x, y, w, h)) = ocr_rx.try_recv() {
            let _ = cmd_tx.send(IslandCommand::RunOcrRect { x, y, w, h });
        }
        let preview = registration.as_ref().map(|r| r.preview()).unwrap_or_default();
        let drop_ready = preview.count > 0;
        let to_stage = |[x, y]: [i32; 2]| [
            (x - bridge.stage_left) as f32 / bridge.dpi_scale,
            (y - bridge.stage_top) as f32 / bridge.dpi_scale,
        ];
        let drop_cursor = to_stage(preview.screen);
        let mut origin = None;
        let mut all_new_files = std::mem::take(&mut bridge.pending_drops);
        if let Some(reg) = &registration {
            for batch in reg.drops.try_iter() {
                origin = Some(to_stage(batch.screen));
                all_new_files.extend(batch.paths);
            }
        }
        while let Ok(picked) = file_pick_rx.try_recv() {
            all_new_files.extend(picked);
        }
        if !all_new_files.is_empty() {
            let added = shelf.add(all_new_files);
            if added > 0 {
                shelf_changed = true;
                if let Some(point) = origin {
                    suction = Some(SuctionAnimState::new(point, added));
                }
                shelf_page = ToolPage::default();
                dirty = true;
                mode = IslandMode::Expanded;
                tab = ExpandedTab::Tools;
                tools_sub = ToolsSubTab::Shelf;
                toast = Some(ToastState {
                    title: locale.t("shelf").into(),
                    body: locale.format("stashed", &[("count", &added.to_string())]),
                    until_sec: start_instant.elapsed().as_secs_f32() + 2.8,
                });
            }
        }
        for hk in bridge.pending_hotkeys.drain(..) {
            match hk {
                HOTKEY_PALETTE_ID => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Palette;
                    palette.query.clear();
                    palette.results = palette_index.search("", &locale);
                    palette.selected = 0;
                    unsafe {
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
                HOTKEY_NOTES_ID => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Notes;
                    unsafe { let _ = SetForegroundWindow(hwnd); }
                }
                HOTKEY_MIC_ID => {
                    let _ = cmd_tx.send(IslandCommand::ToggleMic);
                }
                HOTKEY_PIN_ID => {
                    let (title, body) = match crate::fullscreen::toggle_foreground_pin(hwnd) {
                        Some((true, name)) => ("window_pinned", name),
                        Some((false, name)) => ("window_unpinned", name),
                        None => ("window_pin_failed", locale.t("retry").into()),
                    };
                    toast = Some(ToastState {
                        title: locale.t(title).into(), body,
                        until_sec: start_instant.elapsed().as_secs_f32() + 2.5,
                    });
                }
                HOTKEY_OCR_ID => {
                    spawn_region_picker(ocr_tx.clone());
                }
                _ => {}
            }
        }

        // 3. Handle Tray actions
        let mut change_caffeine = caffeine.expired(Instant::now()).then_some(None);
        let mut next_language = None;
        let mut select_display = None;
        while let Some(action) = tray.poll_action() {
            dirty = true;
            match action {
                TrayAction::OpenPalette => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Palette;
                    palette.query.clear();
                    palette.results = palette_index.search("", &locale);
                    palette.selected = 0;
                    unsafe {
                        let _ = SetForegroundWindow(hwnd);
                    }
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
                        toast = Some(ToastState {
                            title: locale.t("key_unavailable").into(),
                            body: format!("Ctrl+Shift+{}", key as char),
                            until_sec: start_instant.elapsed().as_secs_f32() + 3.0,
                        });
                    }
                    tray.sync_labels(&config, &displays);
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
                    config.run_at_startup = !config.run_at_startup;
                    let _ = cmd_tx.send(IslandCommand::SetStartup(config.run_at_startup));
                    let _ = config.save();
                    tray.sync_labels(&config, &displays);
                }
                TrayAction::DemoSplit => {
                    agents.demo_split_active = !agents.demo_split_active;
                    if mode == IslandMode::Expanded {
                        mode = IslandMode::Compact;
                    }
                }
                TrayAction::DemoPermission => {
                    agents.pending_permission = Some(PendingPermission {
                        request_id: "demo-perm".into(),
                        agent: AgentKind::ClaudeCode,
                        tool_name: "Bash".into(),
                        summary: "cargo test --workspace (demo)".into(),
                    });
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Agents;
                }
                TrayAction::OpenConfig => {
                    let _ = config.save();
                    let p = HSTRING::from(Config::config_path().to_string_lossy().to_string());
                    unsafe {
                        ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL);
                    }
                }
                TrayAction::Quit => break 'main_loop,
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
                    Update::Show(notice) if !is_parked => banner.push(notice),
                    Update::Show(_) => {}
                    Update::Removed(id) => { banner.dismiss(id); }
                }
            }
        }
        if let Some(key) = access_error {
            subscription = None;
            banner = Banner::default();
            config.live_notifications = false;
            let _ = config.save();
            tray.sync_labels(&config, &displays);
            toast = Some(ToastState {
                title: locale.t("notices").into(),
                body: locale.t(key).into(),
                until_sec: start_instant.elapsed().as_secs_f32() + 7.0,
            });
        }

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
            let target = if bridge.mouse_down { None } else { monitors::cursor(&displays) };
            select_display = follow.poll(current_display, target, Instant::now());
        }
        if let Some(index) = select_display {
            let display = &displays[index];
            let moved = mon_rect != display.rect;
            current_display = index;
            if moved || refresh {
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
                renderer.update_stage_screen_rect(sl, st, dpi)?;
                dirty = true;
                if moved {
                    bridge.hovered = false;
                    sp_drop = Spring::new(0.0, 290.0, 18.5);
                    last_fg_check = Instant::now() - Duration::from_secs(1);
                    last_fs_check = last_fg_check;
                }
            }
        }

        // Scrolling a tool should never change the system volume.
        if bridge.pending_wheel_steps != 0 {
            let steps = std::mem::take(&mut bridge.pending_wheel_steps);
            if mode == IslandMode::Expanded && tab == ExpandedTab::Tools {
                match tools_sub {
                    ToolsSubTab::Notes => notes.page.advance(-steps, notes.rows.len()),
                    ToolsSubTab::Shelf => shelf_page.advance(-steps, shelf.items.len()),
                    ToolsSubTab::Clips => clips_page.advance(-steps, clips.len()),
                    ToolsSubTab::Palette => {
                        palette.selected = palette.selected.saturating_add_signed(-steps as isize)
                            .min(palette.results.len().saturating_sub(1));
                    }
                    ToolsSubTab::Focus => {}
                }
            } else {
                let next_vol = (audio.master_volume + steps as f32 * 0.05).clamp(0.0, 1.0);
                audio.master_volume = next_vol;
                let _ = cmd_tx.send(IslandCommand::SetMasterVolume(next_vol));
                last_vol_hud_at = Some(Instant::now());
            }
        }

        // 6. Handle live slider drag-scrubbing and Clicks on HitZones
        if let Some((x, y)) = bridge.press_origin.take() {
            pressed_zone = hit_zones.iter().rev().find(|z| z.contains(x, y)).map(|z| z.id);
            shelf_drag = pressed_zone.and_then(|pressed| {
                if let HitZoneId::ShelfRow(id) = pressed { Some((id, x, y)) } else { None }
            });
        }
        if !bridge.mouse_down {
            shelf_drag = None;
            active_drag_zone = None;
        }
        if let Some((dx, dy)) = bridge.pending_drag_pos.take() {
            if let (Some((id, x, y)), Some(reg)) = (shelf_drag, &registration) {
                if (dx - x).hypot(dy - y) >= 5.0 {
                    shelf_drag = None;
                    bridge.mouse_down = false;
                    let paths = shelf.paths_for(id);
                    if !paths.is_empty() {
                        if let Err(err) = reg.export(&paths) {
                            tracing::warn!("File drag failed: {err}");
                        }
                    }
                    bridge.pending_clicks.clear();
                    continue;
                }
            }
            if active_drag_zone.is_none() {
                active_drag_zone = hit_zones
                    .iter()
                    .rev()
                    .find(|z| {
                        matches!(
                            z.id,
                            HitZoneId::MediaSeekBar
                                | HitZoneId::MasterVolumeBar
                                | HitZoneId::BrightnessBar
                                | HitZoneId::AppVolumeBar(_)
                        ) && z.contains(dx, bridge.cursor_xy[1])
                    })
                    .copied();
            }
            if let Some(dz) = active_drag_zone {
                let frac = ((dx - dz.left) / (dz.right - dz.left).max(1.0)).clamp(0.0, 1.0);
                match dz.id {
                    HitZoneId::MediaSeekBar => {
                        let target_ms = (media.duration_ms as f32 * frac) as i64;
                        let _ = cmd_tx.send(IslandCommand::MediaSeekMs(target_ms));
                    }
                    HitZoneId::MasterVolumeBar => {
                        audio.master_volume = frac;
                        let _ = cmd_tx.send(IslandCommand::SetMasterVolume(frac));
                    }
                    HitZoneId::BrightnessBar => {
                        let lvl = (frac * 100.0).round().clamp(0.0, 100.0) as u8;
                        brightness.level = lvl;
                        let _ = cmd_tx.send(IslandCommand::SetBrightness(lvl));
                    }
                    HitZoneId::AppVolumeBar(pid) => {
                        if let Some(s) = audio.sessions.iter_mut().find(|s| s.pid == pid) {
                            s.volume = frac;
                        }
                        let _ = cmd_tx.send(IslandCommand::SetAppVolume { pid, volume: frac });
                    }
                    _ => {}
                }
            }
        }

        let clicks: Vec<(f32, f32)> = bridge.pending_clicks.drain(..).collect();
        for (cx, cy) in clicks {
            let pressed = pressed_zone.take();
            let hit = hit_zones
                .iter()
                .rev()
                .find(|z| z.contains(cx, cy))
                .copied();
            if let Some(zone) = hit {
                match zone.id {
                    HitZoneId::DismissNotification(id) => { banner.dismiss(id); }
                    HitZoneId::OpenNotification(id) => {
                        if let Some(notice) = banner.dismiss(id) {
                            if open_sender(&notice.app_id).is_err() {
                                toast = Some(ToastState {
                                    title: notice.app,
                                    body: locale.t("notice_launch_failed").into(),
                                    until_sec: start_instant.elapsed().as_secs_f32() + 4.0,
                                });
                            }
                        }
                    }
                    HitZoneId::IslandBody => {
                        if mode != IslandMode::Expanded {
                            mode = IslandMode::Expanded;
                            if agents.pending_permission.is_some() {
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
                    HitZoneId::TabAgents => tab = ExpandedTab::Agents,
                    HitZoneId::TabSystem => tab = ExpandedTab::System,
                    HitZoneId::ToolsPage(delta) => match tools_sub {
                        ToolsSubTab::Notes => notes.page.advance(delta, notes.rows.len()),
                        ToolsSubTab::Shelf => shelf_page.advance(delta, shelf.items.len()),
                        ToolsSubTab::Clips => clips_page.advance(delta, clips.len()),
                        _ => {}
                    },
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
                    HitZoneId::ToolsSubClips => tools_sub = ToolsSubTab::Clips,
                    HitZoneId::ToolsSubFocus => tools_sub = ToolsSubTab::Focus,
                    HitZoneId::ToolsSubPalette => {
                        tools_sub = ToolsSubTab::Palette;
                        unsafe {
                            let _ = SetForegroundWindow(hwnd);
                        }
                    }
                    HitZoneId::TriggerOcr => {
                        mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
                        spawn_region_picker(ocr_tx.clone());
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
                            let p = HSTRING::from(item.path.clone());
                            unsafe {
                                ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL);
                            }
                        }
                    }
                    HitZoneId::ShelfRemove(id) => {
                        shelf.items.retain(|s| s.id != id);
                        shelf.selected.retain(|v| *v != id);
                        shelf_changed = true;
                        shelf_page.advance(0, shelf.items.len());
                    }
                    HitZoneId::ShelfClear => {
                        shelf.items.clear();
                        shelf.selected.clear();
                        shelf_changed = true;
                        shelf_page = ToolPage::default();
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
                            execute_palette_action(
                                entry.action,
                                &cmd_tx,
                                &mut config,
                                &tray, &displays,
                                &mut mode,
                                &mut tab,
                                &mut tools_sub,
                                &mut pomodoro,
                                &media,
                                &ocr_tx,
                            );
                        }
                    }
                    HitZoneId::BrightnessBar => {
                        let frac = ((cx - zone.left) / (zone.right - zone.left).max(1.0)).clamp(0.0, 1.0);
                        let lvl = (frac * 100.0).round().clamp(0.0, 100.0) as u8;
                        brightness.level = lvl;
                        let _ = cmd_tx.send(IslandCommand::SetBrightness(lvl));
                    }
                    HitZoneId::MediaPrev => {
                        let _ = cmd_tx.send(IslandCommand::MediaPrev);
                    }
                    HitZoneId::MediaToggle => {
                        let _ = cmd_tx.send(IslandCommand::MediaToggle);
                    }
                    HitZoneId::MediaNext => {
                        let _ = cmd_tx.send(IslandCommand::MediaNext);
                    }
                    HitZoneId::MediaSeekBar => {
                        let frac = ((cx - zone.left) / (zone.right - zone.left).max(1.0)).clamp(0.0, 1.0);
                        let target_ms = (media.duration_ms as f32 * frac) as i64;
                        let _ = cmd_tx.send(IslandCommand::MediaSeekMs(target_ms));
                    }
                    HitZoneId::NextOutputs => outputs.next_page(),
                    HitZoneId::ChooseOutput(index) => {
                        if !outputs.switching {
                            if let Some(device) = outputs.devices.get(index) {
                                outputs.feedback = None;
                                outputs.switching = cmd_tx.send(IslandCommand::SetAudioOutput(device.id.clone())).is_ok();
                            }
                        }
                    }
                    HitZoneId::MicMute(state) => {
                        if pressed != Some(zone.id) { continue; }
                        if let Some(muted) = state {
                            let _ = cmd_tx.send(IslandCommand::SetMicMuted(!muted));
                        } else {
                            toast = Some(ToastState {
                                title: locale.t("mic_error").into(),
                                body: locale.t("default_mic").into(),
                                until_sec: start_instant.elapsed().as_secs_f32() + 2.0,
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
                    HitZoneId::MasterMute => {
                        let _ = cmd_tx.send(IslandCommand::ToggleMasterMute);
                    }
                    HitZoneId::MasterVolumeBar => {
                        let frac = ((cx - zone.left) / (zone.right - zone.left).max(1.0)).clamp(0.0, 1.0);
                        audio.master_volume = frac;
                        let _ = cmd_tx.send(IslandCommand::SetMasterVolume(frac));
                    }
                    HitZoneId::AppVolumeBar(pid) => {
                        let frac = ((cx - zone.left) / (zone.right - zone.left).max(1.0)).clamp(0.0, 1.0);
                        if let Some(s) = audio.sessions.iter_mut().find(|s| s.pid == pid) {
                            s.volume = frac;
                        }
                        let _ = cmd_tx.send(IslandCommand::SetAppVolume { pid, volume: frac });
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
                    HitZoneId::CycleLanguage => {
                        next_language = Some(match config.language.as_str() {
                            "auto" => "vi",
                            "vi" => "en",
                            _ => "auto",
                        });
                    }
                    HitZoneId::ToggleStartup => {
                        config.run_at_startup = !config.run_at_startup;
                        let _ = cmd_tx.send(IslandCommand::SetStartup(config.run_at_startup));
                        let _ = config.save();
                        tray.sync_labels(&config, &displays);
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
                match shelf.persist(config.remember_shelf) {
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
            toast = Some(ToastState {
                title: locale.t("awake").into(),
                body: locale.t(key).into(),
                until_sec: start_instant.elapsed().as_secs_f32() + 2.0,
            });
        }
        if let Some(code) = next_language {
            config.language = code.to_owned();
            locale = island_core::i18n::Locale::load(code, ui_language);
            palette_index = PaletteIndex::build(&locale);
            palette.results = palette_index.search(&palette.query, &locale);
            palette.selected = 0;
            renderer.clear_text_cache();
            if let Err(err) = tray.rebuild(&config, &locale, &displays) {
                tracing::warn!("Tray language update failed: {err}");
            }
            let _ = config.save();
        }

        // 6b. Only the active text tool receives keyboard events.
        bridge.keyboard_capture_active =
            mode == IslandMode::Expanded && tab == ExpandedTab::Tools && matches!(tools_sub, ToolsSubTab::Palette | ToolsSubTab::Notes);
        let keys: Vec<KeyAction> = bridge.pending_keys.drain(..).collect();
        for ka in keys {
            if !bridge.keyboard_capture_active {
                continue;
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
                    if let Some(text) = island_providers::clipboard::paste_text() {
                        palette.query.extend(text.chars().filter(|c| !c.is_control()).take(512));
                        palette.results = palette_index.search(&palette.query, &locale);
                        palette.selected = 0;
                    }
                }
                KeyAction::Char(ch) => {
                    palette.query.push(ch);
                    palette.results = palette_index.search(&palette.query, &locale);
                    palette.selected = 0;
                }
                KeyAction::Backspace => {
                    palette.query.pop();
                    palette.results = palette_index.search(&palette.query, &locale);
                    palette.selected = 0;
                }
                KeyAction::Up => {
                    palette.selected = palette.selected.saturating_sub(1);
                }
                KeyAction::Down => {
                    let max_i = palette.results.len().saturating_sub(1);
                    palette.selected = (palette.selected + 1).min(max_i);
                }
                KeyAction::Enter => {
                    if let Some(entry) = palette.results.get(palette.selected).cloned() {
                        execute_palette_action(
                            entry.action,
                            &cmd_tx,
                            &mut config,
                            &tray, &displays,
                            &mut mode,
                            &mut tab,
                            &mut tools_sub,
                            &mut pomodoro,
                            &media,
                            &ocr_tx,
                        );
                    }
                }
                KeyAction::Escape => {
                    mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
                }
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

        if mode != IslandMode::Expanded || tab != ExpandedTab::Tools || tools_sub != ToolsSubTab::Notes {
            if !notes.draft.is_empty() || notes.editing.is_some() { notes.commit(); }
        }
        notes.flush();

        // 8. Fullscreen detector & Topmost upkeep
        if last_fs_check.elapsed() >= Duration::from_millis(400) {
            last_fs_check = Instant::now();
            let should_park = config.hide_in_fullscreen && is_foreground_fullscreen(hwnd);
            if should_park && !is_parked {
                is_parked = true;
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

        if !is_parked && last_topmost.elapsed() >= Duration::from_millis(1000) {
            last_topmost = Instant::now();
            ensure_topmost(hwnd);
        }

        if is_parked {
            std::thread::sleep(Duration::from_millis(120));
            last_frame = Instant::now();
            continue;
        }

        // 9. Top-edge hover wake, Smart Tab-Strip Auto-Dodge & 1:1 SDF click-through logic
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
        let inside_island_now = has_cur && sp_drop.value > 0.15 && sdf_island(lx_cur, ly_cur, &bridge.layout) <= 1.0;

        if last_fg_check.elapsed() >= Duration::from_millis(80) {
            last_fg_check = Instant::now();
            let center_sx = bridge.stage_left + (STAGE_W * 0.5 * bridge.dpi_scale).round() as i32;
            window_under_top = has_top_bar_window_under(hwnd, mon_rect, center_sx);
        }
        let lbutton_down_now = (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0;
        let alt_down_now = (unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } as u16 & 0x8000) != 0;
        let now_sec = start_instant.elapsed().as_secs_f32();
        // Only OLE can confirm CF_HDROP. Briefly expose the narrow top strip
        // during an external drag, then pass rejected formats through until release.
        bridge.probe_drop = registration.as_ref().is_some_and(|r| r.can_probe(lbutton_down_now))
            && !bridge.mouse_down && has_cur
            && ((lx_cur - STAGE_W * 0.5).abs() < 116.0 && (0.0..=42.0).contains(&ly_cur)
                || inside_island_now);
        let tab_dodge_active = has_cur
            && tab_guard.step(
                now_sec,
                lx_cur,
                ly_cur,
                bridge.layout.center_x,
                bridge.layout.width * 0.5,
                inside_island_now,
                mode == IslandMode::Expanded,
                TabGuard::enabled_for_drag(config.cursor_yield, preview.count),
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

        let vol_hud_on = last_vol_hud_at.is_some_and(|t| t.elapsed() < Duration::from_millis(1400));
        let now_toast_active = toast.as_ref().is_some_and(|t| now_sec < t.until_sec);
        let show_notice = mode != IslandMode::Expanded && !drop_ready && suction.is_none();
        banner.tick(last_frame.elapsed().as_secs_f32().min(0.1),
            !show_notice || bridge.hovered || tab_dodge_active || sp_drop.value < 0.9);
        let notice = banner.active.as_ref().filter(|_| show_notice);
        let base_should_show = notice.is_some() || drop_ready || suction.is_some() || !config.auto_hide_when_idle
            || mode == IslandMode::Expanded
            || media.active
            || pomodoro.running
            || now_toast_active
            || agents.has_live_activity()
            || notes.pinned().is_some()
            || caffeine.minutes().is_some()
            || privacy.mic_active
            || privacy.cam_active
            || vol_hud_on
            || hover_awake
            || Instant::now() < welcome_until;
        let should_show = base_should_show && !tab_dodge_active;

        sp_drop.set_target(if should_show { 1.0 } else { 0.0 });

        // 10. Update Spring Targets
        let is_notch = config.shape_mode == ShapeMode::MacBookNotch;
        let has_split = notice.is_none() && !drop_ready && !is_notch && mode != IslandMode::Expanded && agents.has_live_activity();

        let (t_w, t_h, t_r, t_top) = match mode {
            IslandMode::Expanded => (
                if is_notch { 404.0 } else { 392.0 },
                (if is_notch { 178.0 } else { 174.0 })
                    + match tab {
                        ExpandedTab::AudioMixer => 50.0,
                        ExpandedTab::System => 34.0,
                        ExpandedTab::Tools if tools_sub == ToolsSubTab::Notes => 42.0,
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
                if now_toast_active {
                    if bridge.hovered { 210.0 } else { 200.0 }
                } else if is_notch {
                    (if bridge.hovered { 148.0 } else { 138.0 })
                        + if agents.has_live_activity() || pomodoro.running { 28.0 } else { 0.0 }
                } else if bridge.hovered {
                    104.0
                } else {
                    94.0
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

        let (t_w, t_h, t_r) = if drop_ready {
            (244.0, 46.0, if is_notch { 13.0 } else { 23.0 })
        } else if notice.is_some() {
            (356.0, 75.0, if is_notch { 15.0 } else { 23.0 })
        } else if mode != IslandMode::Expanded {
            let shelf_width = if shelf.items.is_empty() { 0.0 } else { 38.0 };
            let mic_width = if privacy.mic_active || mic_muted == Some(true) { 46.0 } else { 0.0 };
            let cup_width = if caffeine.minutes().is_some() { 28.0 } else { 0.0 };
            let pin_width = if notes.pinned().is_some() { 132.0 } else { 0.0 };
            (t_w + shelf_width + mic_width + cup_width + pin_width, t_h, t_r)
        } else {
            (t_w, t_h, t_r)
        };
        if (sp_width.target - t_w).abs() > 0.5 {
            if t_w > sp_width.value {
                sp_width.set_preset(340.0, 27.0);
                sp_height.set_preset(340.0, 27.0);
            } else {
                sp_width.set_preset(420.0, 34.0);
                sp_height.set_preset(420.0, 34.0);
            }
        }
        sp_width.set_target(t_w);
        sp_height.set_target(t_h);
        sp_radius.set_target(t_r);
        sp_top_y.set_target(t_top);
        sp_notch.set_target(if is_notch { 1.0 } else { 0.0 });
        sp_mat.set_target(if config.material_mode == MaterialMode::Obsidian {
            1.0
        } else {
            0.0
        });
        sp_expand.set_target(if mode == IslandMode::Expanded { 1.0 } else { 0.0 });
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
        sp_yield.set_target(if tab_dodge_active { 0.0 } else { 1.0 });
        sp_cur_light.set_target(if !tab_dodge_active && (inside_island_now || cursor_in_top_zone) {
            1.0
        } else {
            0.0
        });
        sp_vol_hud.set_target(if vol_hud_on { 1.0 } else { 0.0 });

        let dt = last_frame.elapsed().as_secs_f32().clamp(0.001, 0.05);
        last_frame = Instant::now();

        if pomodoro.tick(dt) {
            toast = Some(ToastState {
                title: locale.t("focus_done").into(),
                body: locale.format("completed", &[("mins", &config.pomodoro_minutes.to_string())]),
                until_sec: start_instant.elapsed().as_secs_f32() + 4.0,
            });
        }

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

        let mut animating = false;
        if let Some(anim) = &mut suction {
            if !anim.step(dt) { suction = None; }
            animating = true;
        }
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

        let want_clickthrough = !bridge.probe_drop && !drop_ready
            && (tab_dodge_active || !(drop_opacity > 0.15 && inside_island_now));
        if want_clickthrough != is_clickthrough {
            is_clickthrough = want_clickthrough;
            set_clickthrough(hwnd, is_clickthrough);
        }
        let meniscus_k = if !is_notch && drop_t > 0.02 && drop_t < 0.88 {
            let t_norm = ((drop_t - 0.45) / (0.88 - 0.45)).clamp(0.0, 1.0);
            let smooth = t_norm * t_norm * (3.0 - 2.0 * t_norm);
            28.0 * (1.0 - smooth)
        } else {
            0.0
        };

        bridge.layout = PillLayout {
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
            sub_radius: if drop_opacity > 0.2 { sp_sub_r.value.max(0.0) } else { 0.0 },
            metaball_k: 9.5,
            ceiling_meniscus_k: meniscus_k,
            reach_x: sp_reach_x.value,
            reach_y: sp_reach_y.value,
        };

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
        let snap = UiSnapshot {
            mode,
            tab,
            tools_sub,
            notes: &notes,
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
            layout: &bridge.layout,
            config: &config,
            locale: &locale,
            media: &media,
            audio: &audio,
            outputs: &outputs,
            privacy: &privacy,
            mic_muted,
            caffeine: caffeine.minutes(),
            battery: &battery,
            brightness: &brightness,
            agents: &agents,
            shelf: &shelf.items,
            selected_files: &shelf.selected,
            drop_count: preview.count,
            suction,
            clips: &clips,
            pomodoro: &pomodoro,
            palette: &palette,
            toast: toast.as_ref(),
            notice,
            notice_elapsed: banner.elapsed,
            copy_feedback: copy_feedback.and_then(|(ok, until)| (time_sec < until).then_some(ok)),
            active_drag_id: active_drag_zone.map(|z| z.id),
            drag_vel_x: bridge.drag_vel_x,
            live_capture_active: false,
            volume_hud_alpha: sp_vol_hud.value,
        };

        let visible = drop_opacity > 0.01;
        let interactive = drop_ready || animating || bridge.hovered || active_drag_zone.is_some()
            || mode == IslandMode::Expanded || cursor_in_top_zone;
        update_activity(if !visible {
            ProviderActivity::Idle
        } else if mode == IslandMode::Expanded && tab == ExpandedTab::AudioMixer {
            ProviderActivity::Mixer
        } else if media.playing && (mode == IslandMode::Compact
            || (mode == IslandMode::Expanded && tab == ExpandedTab::Media)) {
            ProviderActivity::Spectrum
        } else if interactive {
            ProviderActivity::Active
        } else {
            ProviderActivity::Idle
        });
        dirty |= renderer.update_capture(
            visible && config.material_mode != MaterialMode::Obsidian,
            interactive,
        );
        let active_motion = notice.is_some() || drop_ready || animating
            || media.playing
            || pomodoro.running
            || now_toast_active
            || (mode != IslandMode::Expanded && notes.pinned().is_some_and(|n| n.text.chars().count() > 13))
            || (bridge.keyboard_capture_active && tools_sub == ToolsSubTab::Palette)
            || (media.active && !media.title.is_empty()
                && (mode == IslandMode::Compact
                    || (mode == IslandMode::Expanded && tab == ExpandedTab::Media)))
            || bridge.hovered
            || sp_cur_light.value > 0.02
            || has_split
            || vol_hud_on;
        if frames.needs_render(visible, dirty, active_motion) {
            if renderer.render_frame(
                &snap,
                sp_mat.value.clamp(0.0, 1.0),
                bridge.cursor_xy,
                sp_cur_light.value.clamp(0.0, 1.0),
                accent_rgb,
                accent_strength,
                &mut hit_zones,
            ).is_ok() {
                frames.presented(visible, active_motion);
                presentations = presentations.saturating_add(1);
                bridge.over_interactive_widget = hit_zones.iter().rev().any(|z| {
                    z.id != HitZoneId::IslandBody && z.contains(bridge.cursor_xy[0], bridge.cursor_xy[1])
                });
            } else {
                frames = FrameState::default();
            }
        }

        if trace_frames && frame_sample.elapsed() >= Duration::from_secs(2) {
            tracing::info!(
                ?mode, ?tab, visible, animating, dirty, has_split, active_motion,
                hover = bridge.hovered, media = media.active, playing = media.playing,
                toast = now_toast_active, timer = pomodoro.running,
                fps = presentations as f32 / frame_sample.elapsed().as_secs_f32(),
                "frame sample"
            );
            frame_sample = Instant::now();
            presentations = 0;
        }
        if active_motion && (visible || should_show) {
            unsafe {
                let _ = DwmFlush();
            }
        } else if in_stage_box {
            std::thread::sleep(Duration::from_millis(12));
        } else {
            std::thread::sleep(Duration::from_millis(32));
        }
    }

    notes.commit();
    notes.flush();
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_NOTES_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_OCR_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PIN_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_MIC_ID);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn execute_palette_action(
    action: PaletteAction,
    cmd_tx: &Sender<IslandCommand>,
    config: &mut Config,
    tray: &TrayController,
    displays: &[monitors::Display],
    mode: &mut IslandMode,
    tab: &mut ExpandedTab,
    tools_sub: &mut ToolsSubTab,
    pomodoro: &mut PomodoroState,
    media: &MediaState,
    ocr_tx: &Sender<(i32, i32, i32, i32)>,
) {
    match action {
        PaletteAction::CopyText(text) => {
            let _ = cmd_tx.send(IslandCommand::CopyText(text));
            *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
        }
        PaletteAction::LaunchPath(path) | PaletteAction::OpenUrl(path) => {
            let hs = HSTRING::from(path);
            unsafe {
                ShellExecuteW(None, w!("open"), &hs, None, None, SW_SHOWNORMAL);
            }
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
                *mode = IslandMode::Expanded;
                *tab = ExpandedTab::Tools;
                *tools_sub = ToolsSubTab::Clips;
            }
            BuiltinCmd::TogglePomodoro => {
                pomodoro.toggle();
                *tab = ExpandedTab::Tools;
                *tools_sub = ToolsSubTab::Focus;
            }
            BuiltinCmd::OpenSettings => {
                unsafe {
                    ShellExecuteW(None, w!("open"), w!("ms-settings:"), None, None, SW_SHOWNORMAL);
                }
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
            BuiltinCmd::OpenTerminal => {
                unsafe {
                    ShellExecuteW(None, w!("open"), w!("wt.exe"), None, None, SW_SHOWNORMAL);
                }
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
            }
            BuiltinCmd::OpenExplorer => {
                unsafe {
                    ShellExecuteW(None, w!("open"), w!("explorer.exe"), None, None, SW_SHOWNORMAL);
                }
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

fn open_sender(app_id: &str) -> windows_core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{AO_NONE, ApplicationActivationManager, IApplicationActivationManager};
    unsafe {
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        manager.ActivateApplication(&HSTRING::from(app_id), None, AO_NONE)?;
    }
    Ok(())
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
        WM_MOUSEACTIVATE => {
            if st.keyboard_capture_active {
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
            st.pending_drops.extend(drop_target::read_paths(hdrop));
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
                } else if vk == VK_UP.0 {
                    st.pending_keys.push(KeyAction::Up);
                } else if vk == VK_DOWN.0 {
                    st.pending_keys.push(KeyAction::Down);
                } else if vk == VK_RETURN.0 {
                    st.pending_keys.push(KeyAction::Enter);
                } else if vk == VK_ESCAPE.0 {
                    st.pending_keys.push(KeyAction::Escape);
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
                || sdf_island(lx, ly, &st.layout) <= 2.5 {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }
        WM_SETCURSOR => {
            let cursor_id = if st.over_interactive_widget {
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
            st.hovered = true;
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
            st.mouse_down = false;
            st.cursor_speed_px_s = 0.0;
            st.drag_vel_x = 0.0;
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let lx = ((lparam.0 as i32 & 0xFFFF) as i16 as f32) / st.dpi_scale;
            let ly = (((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as f32) / st.dpi_scale;
            st.mouse_down = true;
            st.press_origin = Some((lx, ly));
            st.pending_drag_pos = Some((lx, ly));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let lx = ((lparam.0 as i32 & 0xFFFF) as i16 as f32) / st.dpi_scale;
            let ly = (((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as f32) / st.dpi_scale;
            st.mouse_down = false;
            st.pending_clicks.push((lx, ly));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            st.wheel_remainder += i32::from(delta);
            st.pending_wheel_steps += st.wheel_remainder / 120;
            st.wheel_remainder %= 120;
            LRESULT(0)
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

#[derive(Default)]
struct FrameState {
    visible: Option<bool>,
    moving: bool,
}

impl FrameState {
    fn needs_render(&self, visible: bool, dirty: bool, moving: bool) -> bool {
        // Clear once on hide and present the final settled position after motion.
        self.visible != Some(visible) || (visible && (dirty || moving || self.moving))
    }

    fn presented(&mut self, visible: bool, moving: bool) {
        self.visible = Some(visible);
        self.moving = moving;
    }
}

#[cfg(test)]
mod frame_tests {
    use super::FrameState;

    #[test]
    fn hide_clears_once_and_wake_redraws() {
        let mut frames = FrameState::default();
        assert!(frames.needs_render(true, false, false));
        frames.presented(true, false);
        assert!(frames.needs_render(false, false, false));
        frames.presented(false, true);
        assert!(!frames.needs_render(false, true, true));
        assert!(frames.needs_render(true, false, false));
    }

    #[test]
    fn idle_waits_for_changes_and_motion_has_a_final_frame() {
        let mut frames = FrameState::default();
        frames.presented(true, false);
        assert!(!frames.needs_render(true, false, false));
        assert!(frames.needs_render(true, true, false));
        assert!(frames.needs_render(true, false, true));
        frames.presented(true, true);
        assert!(frames.needs_render(true, false, false));
        frames.presented(true, false);
        assert!(!frames.needs_render(true, false, false));
    }
}
