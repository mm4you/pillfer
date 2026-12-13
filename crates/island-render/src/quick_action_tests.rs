use crate::{
    dcomp::DCompContext,
    ui_pass::{UiPass, UiSnapshot},
};
use anyhow::Result;
use island_core::*;
use windows::{
    Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
    },
    core::w,
};

#[test]
#[ignore = "requires Windows DirectComposition"]
fn render_quick_actions_at_125_percent() -> Result<()> {
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            950,
            425,
            None,
            None,
            None,
            None,
        )?
    };
    let result = DCompContext::new(hwnd, 950, 425, 1.25).and_then(|device| check_frames(device, false));
    unsafe {
        DestroyWindow(hwnd)?;
    }
    result
}

#[test]
#[ignore = "uses Windows WARP, no window, physical GPU, desktop capture or wallpaper"]
fn software_overlay_frames() -> Result<()> {
    check_frames(DCompContext::software(950, 425, 1.25)?, true)
}

fn check_frames(device: DCompContext, test_recovery: bool) -> Result<()> {
    use super::{Renderer, SharedBackdropRect};
    let rect = SharedBackdropRect {
        left: Default::default(),
        top: Default::default(),
        width: Default::default(),
        height: Default::default(),
        enabled: Default::default(),
        interval_ms: Default::default(),
    };
    let mut renderer = Renderer::from_context(device, Default::default(), rect)?;
    assert!(renderer.backdrop_gpu.is_none());
    if test_recovery {
        // Holding a real buffer reference makes DXGI reject ResizeBuffers.
        let held = renderer.dcomp.backbuffer_rtv.clone().unwrap();
        renderer.update_stage_screen_rect(0, 0, 1.);
        assert!(renderer.prepare_device().is_err());
        drop(held);
        renderer.update_stage_screen_rect(0, 0, 1.25);
        renderer.prepare_device()?;
        assert!(renderer.dcomp.backbuffer_rtv.is_some());
        assert!(renderer.dcomp.d2d_target.is_some());
        renderer.rebuilding = true;
    }
    let start = std::time::Instant::now();
    let mut presented = 0;
    let mut retries = 0;
    let mut render = |renderer: &mut Renderer,
                      snap: &UiSnapshot<'_>,
                      zones: &mut Vec<HitZone>|
     -> Result<()> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let blend = if snap.config.material_mode == MaterialMode::Obsidian {
            1.
        } else {
            0.
        };
        loop {
            if renderer.render_frame(snap, blend, snap.cursor_xy, 0., [0.2, 0.4, 0.6], 0., zones)? {
                presented += 1;
                return Ok(());
            }
            retries += 1;
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "Frame stalled after {presented} presentations"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let mut zones = Vec::new();
    for notch in [false, true] {
        for expanded in [false, true] {
            for muted in [false, true] {
                let config = Config {
                    live_backdrop_capture: false,
                    material_mode: if muted {
                        MaterialMode::Obsidian
                    } else {
                        MaterialMode::LiquidGlass
                    },
                    shape_mode: if notch {
                        ShapeMode::MacBookNotch
                    } else {
                        ShapeMode::FloatingPill
                    },
                    ..Default::default()
                };
                let layout = PillLayout {
                    width: match (expanded, notch) {
                        (true, true) => 404.,
                        (true, false) => 392.,
                        (false, true) => 324.,
                        (false, false) => 306.,
                    },
                    height: match (expanded, notch) {
                        (true, true) => 274.,
                        (true, false) => 270.,
                        (false, true) => 30.,
                        (false, false) => 28.,
                    },
                    notch_blend: if notch { 1. } else { 0. },
                    ..Default::default()
                };
                let snap = UiSnapshot {
                    mode: if expanded {
                        IslandMode::Expanded
                    } else {
                        IslandMode::Compact
                    },
                    tab: ExpandedTab::System,
                    tools_sub: ToolsSubTab::Shelf,
                    tool_page: Default::default(),
                    note_focused: true,
                    note_selection: (0, 0),
                    note_preview: None,
                    notes: &Default::default(),
                    expand_t: if expanded { 1. } else { 0. },
                    compact_t: 1.,
                    drop_opacity: 1.,
                    yield_fade: 1.,
                    time_sec: 0.,
                    dt_sec: 0.,
                    cursor_xy: [0., 0.],
                    layout: &layout,
                    config: &config,
                    locale: &island_core::i18n::Locale::load("vi", 0),
                    media: &MediaState {
                        active: true,
                        title: "Audio".into(),
                        ..Default::default()
                    },
                    audio: &Default::default(),
                    outputs: &Default::default(),
                    privacy: &PrivacyState {
                        mic_active: true,
                        ..Default::default()
                    },
                    mic_muted: Some(muted),
                    caffeine: Some(60),
                    update_version: Some("v0.2.10"),
                    download_percent: None,
                    battery: &Default::default(),
                    brightness: &Default::default(),
                    agents: &Default::default(),
                    shelf: &[ShelfItem {
                        id: 1,
                        name: "test".into(),
                        path: String::new(),
                        size_bytes: 0,
                    }],
                    selected_files: &[],
                    shelf_zip_busy: false,
                    drop_count: 0,
                    suction: None,
                    clips: &[],
                    stopwatch_running: false,
                    stopwatch_secs: 0,
                    pomodoro: &PomodoroState::new(25),
                    palette: &Default::default(),
                    toast: None,
                    notice: None,
                    notice_elapsed: 0.,
                    copy_feedback: None,
                    active_drag_id: None,
                    drag_vel_x: 0.,
                    live_capture_active: false,
                    volume_hud_alpha: 0.,
                };
                render(&mut renderer, &snap, &mut zones)?;
                assert_eq!(renderer.backdrop_gpu.is_some(), !muted);
                let mut expected = vec![HitZoneId::MicMute(Some(muted)), HitZoneId::Caffeine];
                if expanded {
                    expected.extend([HitZoneId::CheckUpdates, HitZoneId::DeferUpdate, HitZoneId::SkipUpdate]);
                    expected.extend([30, 60, 120].map(HitZoneId::CaffeineDuration));
                } else {
                    expected.push(HitZoneId::ToolsSubShelf);
                }
                check_controls(&zones, &layout, &expected, 27., 25.);
                if expanded {
                    let downloading = UiSnapshot { download_percent: Some(46), ..snap };
                    render(&mut renderer, &downloading, &mut zones)?;
                    assert!(zones.iter().all(|zone| !matches!(zone.id, HitZoneId::CheckUpdates | HitZoneId::DeferUpdate | HitZoneId::SkipUpdate)));
                    let shelf_snap = UiSnapshot {
                        tab: ExpandedTab::Tools,
                        tools_sub: ToolsSubTab::Shelf,
                        selected_files: &[1],
                        ..snap
                    };
                    render(&mut renderer, &shelf_snap, &mut zones)?;
                    check_controls(&zones, &layout, &[HitZoneId::ShelfCopyPaths, HitZoneId::ShelfOpenFolder, HitZoneId::ShelfZip], 62., 18.);
                    let zipping = UiSnapshot { shelf_zip_busy: true, ..shelf_snap };
                    render(&mut renderer, &zipping, &mut zones)?;
                    assert!(zones.iter().all(|zone| zone.id != HitZoneId::ShelfZip));
                    let unselected = UiSnapshot { selected_files: &[], ..shelf_snap };
                    render(&mut renderer, &unselected, &mut zones)?;
                    assert!(zones.iter().all(|zone| !matches!(zone.id, HitZoneId::ShelfCopyPaths | HitZoneId::ShelfOpenFolder | HitZoneId::ShelfZip)));
                }
                let mut notes = island_core::notes::Notes::default();
                for ch in ['A', 'B', 'C', 'D', 'E'] {
                    notes.todo = true;
                    notes.insert(ch);
                    notes.commit();
                }
                notes.pin(1);
                notes.remove(4);
                notes.edit(2);
                for _ in 0..120 {
                    notes.insert('W');
                }
                let notes_layout = PillLayout {
                    width: layout.width + if expanded { 0. } else { 132. },
                    height: layout.height + if expanded { 8. } else { 0. },
                    ..layout
                };
                let note_snap = UiSnapshot {
                    tab: ExpandedTab::Tools,
                    tools_sub: ToolsSubTab::Notes,
                    note_focused: true,
                    note_selection: (0, 0),
                    note_preview: None,
                    notes: &notes,
                    layout: &notes_layout,
                    ..snap
                };
                render(&mut renderer, &note_snap, &mut zones)?;
                if expanded {
                    let field = zones.iter().find(|z| z.id == HitZoneId::NoteInput).unwrap();
                    let first = renderer.note_position(field.left + 6.);
                    let last = renderer.note_position(field.right - 6.);
                    assert!(
                        first > 0 && first < last,
                        "expected horizontal scrolling: {first}..{last}"
                    );
                    assert_eq!(last, notes.draft.encode_utf16().count() as u32);
                }
                let mut ids = vec![HitZoneId::ToolsSubNotes];
                if expanded {
                    ids.extend([
                        HitZoneId::NoteType,
                        HitZoneId::NoteInput,
                        HitZoneId::NoteSave,
                        HitZoneId::NoteUndo,
                        HitZoneId::ToolsPage(1),
                    ]);
                    for i in 0..3 {
                        ids.extend([
                            HitZoneId::NoteCheck(i),
                            HitZoneId::NoteEdit(i),
                            HitZoneId::NotePin(i),
                            HitZoneId::NoteCopy(i),
                            HitZoneId::NoteDelete(i),
                        ]);
                    }
                } else {
                    ids.extend(expected);
                }
                check_controls(&zones, &notes_layout, &ids, 24., 19.);
                if expanded && !muted {
                    let base = PillLayout {
                        height: if notch { 178. } else { 174. },
                        ..layout
                    };
                    let vi = island_core::i18n::Locale::load("vi", 0);
                    let mut example = island_core::notes::Notes::default();
                    example.set_input("Nhắc gọi mẹ".into(), "Nhắc gọi".len());
                    let selection = UiSnapshot {
                        notes: &example,
                        note_selection: (5, 8),
                        locale: &vi,
                        ..note_snap
                    };
                    render(&mut renderer, &selection, &mut zones)?;
                    let field = zones.iter().find(|z| z.id == HitZoneId::NoteInput).unwrap();
                    assert_eq!(renderer.note_position(field.left + 6.), 0);
                    let positions: Vec<_> = (0..120)
                        .map(|i| renderer.note_position(field.left + 6. + i as f32))
                        .collect();
                    assert!(positions.contains(&5) && positions.contains(&8));
                    assert_eq!(positions.last(), Some(&11));
                    preview(
                        &renderer.dcomp,
                        &mut renderer.ui_pass,
                        &selection,
                        &mut zones,
                        "notes",
                    )?;
                    let preedit = UiSnapshot {
                        note_preview: Some(("Nhắc gọi bố", 11)),
                        note_selection: (9, 11),
                        ..selection
                    };
                    preview(
                        &renderer.dcomp,
                        &mut renderer.ui_pass,
                        &preedit,
                        &mut zones,
                        "inline-ime",
                    )?;
                    let player = MediaState {
                        active: true,
                        playing: true,
                        title: "Morning Light".into(),
                        artist: "Studio Session".into(),
                        source_app: "Edge".into(),
                        position_ms: 62000,
                        duration_ms: 242000,
                        ..Default::default()
                    };
                    let media_config = Config {
                        vinyl_artwork: true,
                        ..config.clone()
                    };
                    let media_snap = UiSnapshot {
                        tab: ExpandedTab::Media,
                        locale: &vi,
                        layout: &base,
                        media: &player,
                        config: &media_config,
                        ..snap
                    };
                    preview(
                        &renderer.dcomp,
                        &mut renderer.ui_pass,
                        &media_snap,
                        &mut zones,
                        "player",
                    )?;
                    let shelf_snap = UiSnapshot {
                        tab: ExpandedTab::Tools,
                        tools_sub: ToolsSubTab::Shelf,
                        shelf: &[],
                        ..media_snap
                    };
                    preview(
                        &renderer.dcomp,
                        &mut renderer.ui_pass,
                        &shelf_snap,
                        &mut zones,
                        "shelf",
                    )?;
                }
                let time_layout = PillLayout {
                    width: notes_layout.width + if expanded { 0. } else { 164. },
                    height: if expanded { if notch { 196. } else { 192. } } else { layout.height },
                    ..layout
                };
                let clock_snap = UiSnapshot {
                    tools_sub: ToolsSubTab::Focus,
                    stopwatch_running: true,
                    stopwatch_secs: 2,
                    layout: &time_layout,
                    ..note_snap
                };
                render(&mut renderer, &clock_snap, &mut zones)?;
                if expanded {
                    check_controls(
                        &zones,
                        &time_layout,
                        &[
                            HitZoneId::WatchToggle,
                            HitZoneId::WatchReset,
                        ],
                        50.,
                        23.,
                    );
                    check_controls(&zones, &time_layout, &[HitZoneId::PomodoroAdjust(-1), HitZoneId::PomodoroAdjust(1)], 30., 22.);
                } else {
                    assert_eq!(
                        zones
                            .iter()
                            .filter(|z| z.id == HitZoneId::OpenClocks)
                            .count(),
                        1
                    );
                    check_controls(
                        &zones,
                        &time_layout,
                        &[HitZoneId::OpenClocks, HitZoneId::ToolsSubNotes],
                        70.,
                        24.,
                    );
                }
                if expanded && !notch {
                    let focus_layout = PillLayout { top_y: 12.0, ..time_layout };
                    let focus_locale = island_core::i18n::Locale::load("vi", 0);
                    let focus_preview = UiSnapshot { layout: &focus_layout, locale: &focus_locale, ..clock_snap };
                    let name = if muted { "focus-obsidian" } else { "focus-glass" };
                    preview(&renderer.dcomp, &mut renderer.ui_pass, &focus_preview, &mut zones, name)?;
                    let vi = island_core::i18n::Locale::load("vi", 0);
                    let notice = island_core::notification::Notice {
                        id: 93,
                        app_id: island_core::notification::PILLFER_UPDATE_APP_ID.into(),
                        app: "Pillfer".into(),
                        title: vi.t("update_current").into(),
                        body: String::new(),
                        created_ticks: 0,
                    };
                    let notice_layout = PillLayout {
                        width: 356., height: 75., top_y: 12., ..layout
                    };
                    let notice_snap = UiSnapshot {
                        mode: IslandMode::Idle,
                        notice: Some(&notice),
                        layout: &notice_layout,
                        locale: &vi,
                        ..snap
                    };
                    render(&mut renderer, &notice_snap, &mut zones)?;
                    assert!(renderer.ui_pass.update_logo.is_some());
                    assert!(zones.iter().any(|zone| zone.id == HitZoneId::DismissNotification(93)));
                    let name = if muted { "update-obsidian" } else { "update-glass" };
                    preview(&renderer.dcomp, &mut renderer.ui_pass, &notice_snap, &mut zones, name)?;
                }
                let art_media = MediaState {
                    active: true,
                    playing: true,
                    artwork_rev: 1,
                    artwork_rgba: Some(vec![255; 16 * 16 * 4].into()),
                    artwork_w: 16,
                    artwork_h: 16,
                    ..Default::default()
                };
                let art_config = Config {
                    vinyl_artwork: muted,
                    ..config.clone()
                };
                let art_snap = UiSnapshot {
                    tab: ExpandedTab::Media,
                    media: &art_media,
                    config: &art_config,
                    ..snap
                };
                render(&mut renderer, &art_snap, &mut zones)?;
            }
        }
    }
    assert_eq!(renderer.capture_count(), 0);
    assert_eq!(presented, 52);
    eprintln!(
        "Overlay: {presented} frames through render_frame, {retries} retries in {:?}",
        start.elapsed()
    );
    Ok(())
}

fn check_controls(
    zones: &[HitZone],
    layout: &PillLayout,
    expected: &[HitZoneId],
    width: f32,
    height: f32,
) {
    for &id in expected {
        let z = zones.iter().find(|z| z.id == id).expect("missing control");
        assert!(z.right - z.left >= width && z.bottom - z.top >= height);
        assert!(z.top >= layout.top_y && z.bottom <= layout.top_y + layout.height);
        for other in zones {
            if other.id != HitZoneId::IslandBody && other.id != id {
                assert!(
                    other.left >= z.right
                        || other.right <= z.left
                        || other.top >= z.bottom
                        || other.bottom <= z.top,
                    "{id:?} overlaps {:?}",
                    other.id
                );
            }
        }
    }
}

fn preview(
    device: &DCompContext,
    ui: &mut UiPass,
    snap: &UiSnapshot<'_>,
    zones: &mut Vec<HitZone>,
    name: &str,
) -> Result<()> {
    if std::env::var_os("PILLFER_PREVIEW_DIR").is_none() {
        return Ok(());
    }
    use windows::Win32::Graphics::Direct2D::{Common::*, *};
    let ctx = &device.d2d_ctx;
    let layout = snap.layout;
    let left = layout.center_x - layout.width / 2.;
    let top = layout.top_y;
    let bg = D2D1_COLOR_F {
        r: 0.052,
        g: 0.054,
        b: 0.067,
        a: 1.,
    };
    unsafe {
        ctx.BeginDraw();
        ctx.Clear(None);
        let brush = ctx.CreateSolidColorBrush(&bg, None)?;
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right: left + layout.width,
                bottom: top + layout.height,
            },
            radiusX: 28.,
            radiusY: 28.,
        };
        ctx.FillRoundedRectangle(&shape, &brush);
        ctx.EndDraw(None, None)?;
    }
    ui.render(&device.d2d_factory, ctx, snap, zones)?;
    if let Some(dir) = std::env::var_os("PILLFER_PREVIEW_DIR").filter(|_| layout.notch_blend == 0.)
    {
        let source = device.d2d_target.as_ref().unwrap();
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: source.GetPixelFormat(),
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let size = source.GetPixelSize();
            let staging = ctx.CreateBitmap(size, None, 0, &props)?;
            staging.CopyFromBitmap(None, source, None)?;
            let mapped = staging.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut frame = image::RgbaImage::new(size.width, size.height);
            for (x, y, pixel) in frame.enumerate_pixels_mut() {
                let p = mapped.bits.add((y * mapped.pitch + x * 4) as usize);
                *pixel = image::Rgba([*p.add(2), *p.add(1), *p, *p.add(3)]);
            }
            staging.Unmap()?;
            let scale = device.dpi_scale;
            let preview = image::imageops::crop_imm(
                &frame,
                (left * scale) as u32 - 8,
                (top * scale) as u32 - 8,
                (layout.width * scale) as u32 + 16,
                (layout.height * scale) as u32 + 16,
            );
            preview
                .to_image()
                .save(std::path::PathBuf::from(dir).join(format!("{name}.png")))?;
        }
    }
    device.present()
}
