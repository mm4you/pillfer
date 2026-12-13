use crate::fullscreen::{ensure_topmost, is_foreground_fullscreen};
use crate::region_picker::spawn_region_picker;
use crate::tab_guard::{TabGuard, has_top_bar_window_under};
use crate::tray::{TrayAction, TrayController};
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender};
use island_core::{
    AgentKind, AgentState, AudioState, BatteryState, BrightnessState, BuiltinCmd, ClipEntry,
    Config, ExpandedTab, HitZone, HitZoneId, IslandCommand, IslandEvent, IslandMode, MaterialMode,
    MediaState, PaletteAction, PaletteIndex, PaletteState, PendingPermission, PillLayout,
    PomodoroState, PrivacyState, STAGE_H, STAGE_W, ShapeMode, ShelfItem, Spring, ToastState,
    ToolsSubTab, sdf_island,
};
use island_render::Renderer;
use island_render::ui_pass::UiSnapshot;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HBRUSH, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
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
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, ShellExecuteW};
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

#[derive(Debug, Clone, Copy)]
enum KeyAction {
    Char(char),
    Backspace,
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
    pending_reposition: bool,
    keyboard_capture_active: bool,
    pending_keys: Vec<KeyAction>,
    pending_drops: Vec<String>,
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
            pending_reposition: false,
            keyboard_capture_active: false,
            pending_keys: Vec::new(),
            pending_drops: Vec::new(),
            pending_hotkeys: Vec::new(),
        }
    }
}

pub fn run_island_loop(
    mut config: Config,
    event_rx: Receiver<IslandEvent>,
    cmd_tx: Sender<IslandCommand>,
) -> Result<()> {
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

    let (_mon_rect, init_left, init_top, init_dpi) = compute_stage_placement(None);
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
    let (mut mon_rect, stage_left, stage_top, dpi_scale) = compute_stage_placement(Some(hwnd));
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
    unsafe {
        DragAcceptFiles(hwnd, true);
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID, MOD_ALT, VK_SPACE.0 as u32);
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_OCR_ID,
            MOD_CONTROL | MOD_SHIFT,
            b'O' as u32,
        );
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

    let tray = TrayController::new(&config)?;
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
    let mut media = MediaState::default();
    let mut audio = AudioState::default();
    let mut privacy = PrivacyState::default();
    let mut battery = BatteryState::default();
    let mut brightness = BrightnessState::default();
    let mut agents = AgentState::default();
    let mut shelf: Vec<ShelfItem> = Vec::new();
    let mut next_shelf_id = 1u64;
    let mut clips: Vec<ClipEntry> = Vec::new();
    let mut pomodoro = PomodoroState::new(config.pomodoro_minutes);
    let palette_index = PaletteIndex::build();
    let mut palette = PaletteState {
        query: String::new(),
        results: palette_index.search(""),
        selected: 0,
    };
    let mut toast: Option<ToastState> = None;
    let mut hit_zones: Vec<HitZone> = Vec::new();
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
    let welcome_until = Instant::now() + Duration::from_secs(4);
    let mut last_hover_at: Option<Instant> = None;
    let mut last_frame = Instant::now();
    let mut last_fs_check = Instant::now();
    let mut last_topmost = Instant::now();
    let mut last_vol_hud_at: Option<Instant> = None;
    let mut prev_lbutton_down = false;
    let mut is_parked = false;
    let mut frames_since_idle = 0u32;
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

        // 2. Drain provider events
        while let Ok(ev) = event_rx.try_recv() {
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
        let mut all_new_files: Vec<String> = bridge.pending_drops.drain(..).collect();
        while let Ok(picked) = file_pick_rx.try_recv() {
            all_new_files.extend(picked);
        }
        if !all_new_files.is_empty() {
            let mut added = 0usize;
            for p in all_new_files {
                if shelf.iter().any(|s| s.path.eq_ignore_ascii_case(&p)) {
                    continue;
                }
                let path_obj = Path::new(&p);
                let name = path_obj
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&p)
                    .to_string();
                let size_bytes = std::fs::metadata(path_obj).map(|m| m.len()).unwrap_or(0);
                shelf.insert(
                    0,
                    ShelfItem {
                        id: next_shelf_id,
                        path: p,
                        name,
                        size_bytes,
                    },
                );
                next_shelf_id += 1;
                added += 1;
            }
            shelf.truncate(12);
            if added > 0 {
                mode = IslandMode::Expanded;
                tab = ExpandedTab::Tools;
                tools_sub = ToolsSubTab::Shelf;
                toast = Some(ToastState {
                    title: "File Shelf".into(),
                    body: format!("Stashed {added} file(s)"),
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
                    palette.results = palette_index.search("");
                    palette.selected = 0;
                    unsafe {
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
                HOTKEY_OCR_ID => {
                    spawn_region_picker(ocr_tx.clone());
                }
                _ => {}
            }
        }

        // 3. Handle Tray actions
        while let Some(action) = tray.poll_action() {
            match action {
                TrayAction::OpenPalette => {
                    mode = IslandMode::Expanded;
                    tab = ExpandedTab::Tools;
                    tools_sub = ToolsSubTab::Palette;
                    palette.query.clear();
                    palette.results = palette_index.search("");
                    palette.selected = 0;
                    unsafe {
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
                TrayAction::TriggerOcr => {
                    spawn_region_picker(ocr_tx.clone());
                }
                TrayAction::ToggleShape => {
                    config.shape_mode = match config.shape_mode {
                        ShapeMode::FloatingPill => ShapeMode::MacBookNotch,
                        ShapeMode::MacBookNotch => ShapeMode::FloatingPill,
                    };
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleMaterial => {
                    config.material_mode = match config.material_mode {
                        MaterialMode::LiquidGlass => MaterialMode::Obsidian,
                        MaterialMode::Obsidian => MaterialMode::LiquidGlass,
                    };
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleVinyl => {
                    config.vinyl_artwork = !config.vinyl_artwork;
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleLiveCapture => {
                    config.live_backdrop_capture = !config.live_backdrop_capture;
                    renderer.set_live_capture(config.live_backdrop_capture);
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleAutoHide => {
                    config.auto_hide_when_idle = !config.auto_hide_when_idle;
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleTabDodge => {
                    config.cursor_yield = !config.cursor_yield;
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleFullscreenHide => {
                    config.hide_in_fullscreen = !config.hide_in_fullscreen;
                    let _ = config.save();
                    tray.sync_labels(&config);
                }
                TrayAction::ToggleStartup => {
                    config.run_at_startup = !config.run_at_startup;
                    let _ = cmd_tx.send(IslandCommand::SetStartup(config.run_at_startup));
                    let _ = config.save();
                    tray.sync_labels(&config);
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

        // 4. Handle DPI / Display reposition
        if bridge.pending_reposition {
            bridge.pending_reposition = false;
            let (mr, sl, st, dpi) = compute_stage_placement(Some(hwnd));
            mon_rect = mr;
            bridge.stage_left = sl;
            bridge.stage_top = st;
            bridge.dpi_scale = dpi;
            let pw = (STAGE_W * dpi).round() as i32;
            let ph = (STAGE_H * dpi).round() as i32;
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    sl,
                    st,
                    pw,
                    ph,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            let _ = renderer.update_stage_screen_rect(sl, st, dpi);
        }

        // 5. Handle Mouse Wheel Volume
        if bridge.pending_wheel_steps != 0 {
            let steps = std::mem::take(&mut bridge.pending_wheel_steps);
            let next_vol = (audio.master_volume + steps as f32 * 0.05).clamp(0.0, 1.0);
            audio.master_volume = next_vol;
            let _ = cmd_tx.send(IslandCommand::SetMasterVolume(next_vol));
            last_vol_hud_at = Some(Instant::now());
        }

        // 6. Handle live slider drag-scrubbing and Clicks on HitZones
        if !bridge.mouse_down {
            active_drag_zone = None;
        }
        if let Some((dx, _dy)) = bridge.pending_drag_pos.take() {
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
            let hit = hit_zones
                .iter()
                .rev()
                .find(|z| z.contains(cx, cy))
                .copied();
            if let Some(zone) = hit {
                match zone.id {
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
                    HitZoneId::ToolsSubShelf => tools_sub = ToolsSubTab::Shelf,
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
                    HitZoneId::ShelfCopyFile(id) => {
                        if let Some(item) = shelf.iter().find(|s| s.id == id) {
                            let _ = cmd_tx.send(IslandCommand::CopyFiles(vec![item.path.clone()]));
                        }
                    }
                    HitZoneId::ShelfOpen(id) => {
                        if let Some(item) = shelf.iter().find(|s| s.id == id) {
                            let p = HSTRING::from(item.path.clone());
                            unsafe {
                                ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL);
                            }
                        }
                    }
                    HitZoneId::ShelfRemove(id) => {
                        shelf.retain(|s| s.id != id);
                    }
                    HitZoneId::ShelfClear => {
                        shelf.clear();
                    }
                    HitZoneId::ClipCopy(id) => {
                        if let Some(c) = clips.iter().find(|c| c.id == id) {
                            let _ = cmd_tx.send(IslandCommand::CopyText(c.full_text.clone()));
                            toast = Some(ToastState {
                                title: "Copied".into(),
                                body: c.preview.clone(),
                                until_sec: start_instant.elapsed().as_secs_f32() + 2.2,
                            });
                        }
                    }
                    HitZoneId::PaletteItem(idx) => {
                        if let Some(entry) = palette.results.get(idx).cloned() {
                            execute_palette_action(
                                entry.action,
                                &cmd_tx,
                                &mut config,
                                &tray,
                                &mut mode,
                                &mut tab,
                                &mut tools_sub,
                                &mut pomodoro,
                                &media,
                                &ocr_tx,
                                &mut toast,
                                start_instant.elapsed().as_secs_f32(),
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
                        tray.sync_labels(&config);
                    }
                    HitZoneId::ToggleMaterial => {
                        config.material_mode = match config.material_mode {
                            MaterialMode::LiquidGlass => MaterialMode::Obsidian,
                            MaterialMode::Obsidian => MaterialMode::LiquidGlass,
                        };
                        let _ = config.save();
                        tray.sync_labels(&config);
                    }
                    HitZoneId::ToggleLiveCapture => {
                        config.live_backdrop_capture = !config.live_backdrop_capture;
                        renderer.set_live_capture(config.live_backdrop_capture);
                        let _ = config.save();
                        tray.sync_labels(&config);
                    }
                    HitZoneId::ToggleAutoHide => {
                        config.auto_hide_when_idle = !config.auto_hide_when_idle;
                        let _ = config.save();
                        tray.sync_labels(&config);
                    }
                    HitZoneId::ToggleVinyl => {
                        config.vinyl_artwork = !config.vinyl_artwork;
                        let _ = config.save();
                        tray.sync_labels(&config);
                    }
                    HitZoneId::ToggleStartup => {
                        config.run_at_startup = !config.run_at_startup;
                        let _ = cmd_tx.send(IslandCommand::SetStartup(config.run_at_startup));
                        let _ = config.save();
                        tray.sync_labels(&config);
                    }
                }
            }
        }

        // 6b. Handle Palette keyboard events
        bridge.keyboard_capture_active =
            mode == IslandMode::Expanded && tab == ExpandedTab::Tools && tools_sub == ToolsSubTab::Palette;
        let keys: Vec<KeyAction> = bridge.pending_keys.drain(..).collect();
        for ka in keys {
            if !bridge.keyboard_capture_active {
                continue;
            }
            match ka {
                KeyAction::Char(ch) => {
                    palette.query.push(ch);
                    palette.results = palette_index.search(&palette.query);
                    palette.selected = 0;
                }
                KeyAction::Backspace => {
                    palette.query.pop();
                    palette.results = palette_index.search(&palette.query);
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
                            &tray,
                            &mut mode,
                            &mut tab,
                            &mut tools_sub,
                            &mut pomodoro,
                            &media,
                            &ocr_tx,
                            &mut toast,
                            start_instant.elapsed().as_secs_f32(),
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

        // 8. Fullscreen detector & Topmost upkeep
        if last_fs_check.elapsed() >= Duration::from_millis(400) {
            last_fs_check = Instant::now();
            let should_park = config.hide_in_fullscreen && is_foreground_fullscreen(hwnd);
            if should_park && !is_parked {
                is_parked = true;
                renderer.set_parked(true);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            } else if !should_park && is_parked {
                is_parked = false;
                renderer.set_parked(false);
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
        let tab_dodge_active = has_cur
            && tab_guard.step(
                now_sec,
                lx_cur,
                ly_cur,
                bridge.layout.center_x,
                bridge.layout.width * 0.5,
                inside_island_now,
                mode == IslandMode::Expanded,
                config.cursor_yield,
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
        let base_should_show = !config.auto_hide_when_idle
            || mode == IslandMode::Expanded
            || media.active
            || pomodoro.running
            || now_toast_active
            || agents.has_live_activity()
            || privacy.mic_active
            || privacy.cam_active
            || vol_hud_on
            || hover_awake
            || Instant::now() < welcome_until;
        let should_show = base_should_show && !tab_dodge_active;

        sp_drop.set_target(if should_show { 1.0 } else { 0.0 });

        // 10. Update Spring Targets
        let is_notch = config.shape_mode == ShapeMode::MacBookNotch;
        let has_split = !is_notch && mode != IslandMode::Expanded && agents.has_live_activity();

        let (t_w, t_h, t_r, t_top) = match mode {
            IslandMode::Expanded => (
                if is_notch { 404.0 } else { 392.0 },
                if is_notch { 178.0 } else { 174.0 },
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
                title: "Focus Done!".into(),
                body: format!("Completed {}m session", config.pomodoro_minutes),
                until_sec: start_instant.elapsed().as_secs_f32() + 4.0,
            });
        }

        // Subtle Magnetic Reach toward cursor when nearby outside Floating Pill
        let (reach_tx, reach_ty) = if config.magnetic_reach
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
        let eff_width = (sp_width.value * (1.0 - stretch * 0.65)).max(40.0);
        let eff_height = (sp_height.value * (1.0 + stretch)).max(24.0);
        let drop_opacity = ((drop_t - 0.03) / 0.25).clamp(0.0, 1.0);

        let want_clickthrough = tab_dodge_active || !(drop_opacity > 0.15 && inside_island_now);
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
            expand_t: sp_expand.value,
            compact_t: sp_compact.value,
            drop_opacity,
            yield_fade: sp_yield.value,
            time_sec,
            dt_sec: dt,
            cursor_xy: bridge.cursor_xy,
            layout: &bridge.layout,
            config: &config,
            media: &media,
            audio: &audio,
            privacy: &privacy,
            battery: &battery,
            brightness: &brightness,
            agents: &agents,
            shelf: &shelf,
            clips: &clips,
            pomodoro: &pomodoro,
            palette: &palette,
            toast: toast.as_ref(),
            active_drag_id: active_drag_zone.map(|z| z.id),
            drag_vel_x: bridge.drag_vel_x,
            live_capture_active: false,
            volume_hud_alpha: sp_vol_hud.value,
        };

        if let Ok(zones) = renderer.render_frame(
            &snap,
            sp_mat.value.clamp(0.0, 1.0),
            bridge.cursor_xy,
            sp_cur_light.value.clamp(0.0, 1.0),
            accent_rgb,
            accent_strength,
        ) {
            bridge.over_interactive_widget = zones.iter().rev().any(|z| {
                z.id != HitZoneId::IslandBody && z.contains(bridge.cursor_xy[0], bridge.cursor_xy[1])
            });
            hit_zones = zones;
        }
        let active_motion = animating
            || frames_since_idle < 4
            || media.playing
            || pomodoro.running
            || now_toast_active
            || bridge.keyboard_capture_active
            || (mode == IslandMode::Compact && media.active && !media.title.is_empty())
            || bridge.hovered
            || sp_cur_light.value > 0.02
            || has_split
            || vol_hud_on;
        frames_since_idle = if animating { 0 } else { frames_since_idle.saturating_add(1) };

        if active_motion {
            unsafe {
                let _ = DwmFlush();
            }
        } else if in_stage_box {
            std::thread::sleep(Duration::from_millis(12));
        } else {
            std::thread::sleep(Duration::from_millis(32));
        }
    }

    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_OCR_ID);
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
    mode: &mut IslandMode,
    tab: &mut ExpandedTab,
    tools_sub: &mut ToolsSubTab,
    pomodoro: &mut PomodoroState,
    media: &MediaState,
    ocr_tx: &Sender<(i32, i32, i32, i32)>,
    toast: &mut Option<ToastState>,
    now_sec: f32,
) {
    match action {
        PaletteAction::CopyText(text) => {
            let _ = cmd_tx.send(IslandCommand::CopyText(text.clone()));
            *toast = Some(ToastState {
                title: "Copied Result".into(),
                body: text,
                until_sec: now_sec + 2.5,
            });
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
                tray.sync_labels(config);
            }
            BuiltinCmd::ToggleMaterial => {
                config.material_mode = match config.material_mode {
                    MaterialMode::LiquidGlass => MaterialMode::Obsidian,
                    MaterialMode::Obsidian => MaterialMode::LiquidGlass,
                };
                let _ = config.save();
                tray.sync_labels(config);
            }
            BuiltinCmd::ToggleVinyl => {
                config.vinyl_artwork = !config.vinyl_artwork;
                let _ = config.save();
                tray.sync_labels(config);
            }
            BuiltinCmd::TriggerOcr => {
                *mode = if media.active { IslandMode::Compact } else { IslandMode::Idle };
                spawn_region_picker(ocr_tx.clone());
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

fn spawn_file_picker(tx: Sender<Vec<String>>) {
    std::thread::Builder::new()
        .name("pillfer-file-picker".into())
        .spawn(move || {
            let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Multiselect = $true; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileNames | ForEach-Object { $_ } }";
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

fn compute_stage_placement(hwnd: Option<HWND>) -> (RECT, i32, i32, f32) {
    let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    let dpi_scale = hwnd
        .map(|h| unsafe { GetDpiForWindow(h) } as f32 / 96.0)
        .filter(|&s| s >= 0.75)
        .unwrap_or(1.0);
    let phys_w = (STAGE_W * dpi_scale).round() as i32;
    let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
    let left = mi.rcMonitor.left + (mon_w - phys_w) / 2;
    let top = mi.rcMonitor.top;
    (mi.rcMonitor, left, top, dpi_scale)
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
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let got = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
                    if got > 0 {
                        let p = String::from_utf16_lossy(&buf[..got as usize]);
                        st.pending_drops.push(p);
                    }
                }
            }
            unsafe {
                DragFinish(hdrop);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if st.keyboard_capture_active {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if !ch.is_control() {
                        st.pending_keys.push(KeyAction::Char(ch));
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
                if vk == VK_BACK.0 {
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
            if sdf_island(lx, ly, &st.layout) <= 2.5 {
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
            st.pending_wheel_steps += (delta / 120) as i32;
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
