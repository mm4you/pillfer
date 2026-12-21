use crate::{
    dcomp::DCompContext,
    ui_pass::UiSnapshot,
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

#[test]
#[ignore = "compares Direct3D shader coverage with Win32 hit geometry using WARP"]
fn glass_pixels_match_hit_geometry() -> Result<()> {
    use windows::Win32::Graphics::Direct2D::*;
    let mut device = DCompContext::software(760, 340, 1.)?;
    let glass = crate::glass_pass::GlassPass::new(&device.d3d_device)?;
    let config = Config { material_mode: MaterialMode::Obsidian, ..Default::default() };
    let mut pixels = 0_u64;
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        device.resize((STAGE_W * dpi) as u32, (STAGE_H * dpi) as u32, dpi)?;
        let source = device.d2d_target.as_ref().unwrap();
        let size = unsafe { source.GetPixelSize() };
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: unsafe { source.GetPixelFormat() },
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let staging = unsafe { device.d2d_ctx.CreateBitmap(size, None, 0, &props)? };
        let pill = PillLayout { reach_x: 3.2, reach_y: -1.3, ..Default::default() };
        let cases = [
            pill,
            PillLayout { top_y: 0., notch_blend: 1., reach_x: 0., reach_y: 0., ..pill },
            PillLayout { notch_blend: 0.31, sub_radius: 18., ..pill },
            PillLayout { top_y: 4.3, ceiling_meniscus_k: 17., notch_blend: 0.65, ..pill },
            PillLayout { width: 404., height: 248., corner_radius: 25., ..pill },
        ];
        for layout in cases {
            glass.render(&device.d3d_ctx, device.backbuffer_rtv.as_ref().unwrap(),
                size.width, size.height, dpi, &layout, &config, 1., [0.; 2], 0., [0.; 3],
                0., 1., 1., 0., [0.; 4], None);
            unsafe { staging.CopyFromBitmap(None, source, None)?; }
            let mapped = unsafe { staging.Map(D2D1_MAP_OPTIONS_READ)? };
            let mut first = None;
            let mut inside = 0;
            for y in 0..size.height {
                for x in 0..size.width {
                    let a = unsafe { *mapped.bits.add((y * mapped.pitch + x * 4 + 3) as usize) };
                    let distance = island_core::geometry::sdf_island(
                        (x as f32 + 0.5) / dpi, (y as f32 + 0.5) / dpi, &layout);
                    inside += u32::from(a >= 128);
                    // Exactly on the contour either rounding of half coverage is valid.
                    if (a >= 128) != (distance <= 0.) && distance.abs() > 0.0001 {
                        first.get_or_insert((x, y, distance, a));
                    }
                    pixels += 1;
                }
            }
            unsafe { staging.Unmap()?; }
            assert!(inside > 1000);
            assert_eq!(first, None, "DPI {dpi}, {layout:?}");
        }
    }
    eprintln!("Checked {pixels} pixel centres against D3D11 glass coverage");
    Ok(())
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
                    hardware: None, drive_page: 0,
                    booth: &Default::default(),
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
                    quick_open: false, quick_edit: false, quick_stats: None,
                    settings: false, shortcut_error: false, weather: None,
                    battery: &Default::default(),
                    idle_time: "09:41",
                    idle_date: "21/12",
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
                    image_busy: false,
                    export_feedback: None,
                    qr: None,
                    drop_count: 0,
                    suction: None,
                    clips: &[],
                    stopwatch_running: false,
                    stopwatch_secs: 0,
                    pomodoro: &PomodoroState::new(25),
                    palette: &Default::default(),
                    toast: None,
                    notice: None,
                    expanded_update: None,
                    notice_elapsed: 0.,
                    copy_feedback: None,
                    active_drag_id: None,
                    slider_motion: Default::default(),
                    live_capture_active: false,
                    volume_hud_alpha: 0.,
                };
                render(&mut renderer, &snap, &mut zones)?;
                assert_eq!(renderer.backdrop_gpu.is_some(), !muted);
                let mut expected = vec![HitZoneId::MicMute(Some(muted)), HitZoneId::Caffeine];
                if expanded {
                    expected.extend([HitZoneId::Hardware, HitZoneId::CheckUpdates, HitZoneId::DeferUpdate, HitZoneId::SkipUpdate]);
                    expected.extend([30, 60, 120].map(HitZoneId::CaffeineDuration));
                } else {
                    expected.push(HitZoneId::ToolsSubShelf);
                }
                check_controls(&zones, &layout, &expected, 27., 25.);
                if expanded {
                    if !notch {
                        let name = if muted { "system-pill-obsidian" } else { "system-pill-glass" };
                        preview(&mut renderer, &snap, &mut zones, name)?;
                    }
                    let preferences = UiSnapshot {
                        settings: true,
                        layout: &PillLayout { height: 281., ..layout },
                        ..snap
                    };
                    render(&mut renderer, &preferences, &mut zones)?;
                    check_controls(&zones, preferences.layout, &[HitZoneId::Settings, HitZoneId::WidthBar, HitZoneId::RefractionBar,
                        HitZoneId::FollowCursor, HitZoneId::PaletteShortcut, HitZoneId::OcrShortcut], 55., 18.);
                    if !notch && !muted {
                        preview(&mut renderer, &preferences, &mut zones, "settings")?;
                    }
                    for theme in island_core::config::Theme::ALL {
                        let mut theme_config = config.clone();
                        theme_config.apply_theme(theme);
                        let themed = UiSnapshot { config: &theme_config, ..preferences };
                        render(&mut renderer, &themed, &mut zones)?;
                        if !notch && !muted {
                            preview(&mut renderer, &themed, &mut zones, theme.key())?;
                        }
                    }
                    let editor = UiSnapshot {quick_edit:true, ..preferences};
                    render(&mut renderer, &editor, &mut zones)?;
                    check_controls(&zones,editor.layout,&quick::Tool::ALL.map(HitZoneId::QuickPin),60.,20.);
                    check_controls(&zones,editor.layout,&quick::Tool::ALL.map(HitZoneId::QuickDrag),130.,30.);
                    if muted { preview(&mut renderer,&editor,&mut zones,"quick-editor")?; }
                    let sample = island_core::hardware::Stats {
                        cpu: Some(23.), gpu: Some(8.), gpu_temp: Some(54), cpu_temp: None,
                        network: Some((2.45, 0.17)), memory: Some((10<<30,16<<30)),
                        drives: ['C','D','E','F'].into_iter().map(|letter| island_core::hardware::Drive {
                            letter, used: 137<<30, total: 256<<30, temp: Some(37), solid: Some(true),
                        }).collect(),
                    };
                    let hw_layout = PillLayout { height: if notch {243.} else {239.}, top_y: 12., ..layout };
                    let hw_snap = UiSnapshot { hardware: Some(&sample), layout: &hw_layout, ..snap };
                    render(&mut renderer, &hw_snap, &mut zones)?;
                    check_controls(&zones, &hw_layout, &[HitZoneId::Hardware, HitZoneId::HardwareNext], 45., 19.);
                    if !notch && muted {
                        preview(&mut renderer, &hw_snap, &mut zones, "hardware")?;
                    }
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
                    check_controls(&zones, &layout, &[
                        HitZoneId::ToolsSubShelf, HitZoneId::ToolsSubClips, HitZoneId::ToolsSubNotes,
                        HitZoneId::ToolsSubFocus, HitZoneId::ToolsCamera, HitZoneId::TriggerOcr,
                    ], 45., 21.);
                    check_controls(&zones, &layout, &[HitZoneId::ShelfCopyPaths, HitZoneId::ShelfOpenFolder, HitZoneId::ShelfZip], 62., 18.);
                    let mut sample_image = snap.shelf[0].clone();
                    sample_image.path = "Picture.PNG".into();
                    let export = UiSnapshot {
                        shelf: &[sample_image],
                        layout: &PillLayout { height: layout.height + 47., ..layout },
                        ..shelf_snap
                    };
                    render(&mut renderer, &export, &mut zones)?;
                    use island_core::shelf::ImageAction::*;
                    check_controls(&zones, export.layout, &[Png, Jpeg, WebP, HalfSize].map(HitZoneId::ShelfImage), 60., 18.);
                    if !notch && !muted {
                        preview(&mut renderer, &export, &mut zones, "image-export")?;
                    }
                    let qr_view = island_core::state::QrView {
                        dark: (0..441).map(|i| i % 3 == 1).collect(),
                        width: 21,
                        label: "Photo.png".into(),
                        file: true,
                    };
                    let qr_snap = UiSnapshot { qr: Some(&qr_view), ..shelf_snap };
                    render(&mut renderer, &qr_snap, &mut zones)?;
                    check_controls(&zones, &layout, &[HitZoneId::CloseQr], 60., 20.);
                    assert!(zones.iter().all(|zone| zone.id != HitZoneId::ShelfQr));
                    // Color bars substitute for webcam frames. No camera permission is required.
                    use island_core::booth::{Filter, Frame, Phase, View};
                    let camera_layout = PillLayout {
                        height: if notch { 268. } else { 264. }, top_y: 12., ..layout
                    };
                    let bars = image::RgbaImage::from_fn(640, 360, |x, y| {
                        let rgb = [[217,211,190], [231,169,60], [68,170,178], [72,127,101],
                            [154,99,138], [196,83,67], [51,84,142], [25,29,36]][x as usize / 80];
                        let [r,g,b] = if y < 290 { rgb } else { [(x * 255 / 640) as u8; 3] };
                        image::Rgba([r,g,b,255])
                    });
                    let mut sample = if let Some(path) = std::env::var_os("PILLFER_TEST_CAMERA_IMAGE") {
                        image::open(path)?.resize_to_fill(640, 360, image::imageops::FilterType::Lanczos3).into_rgba8()
                    } else { bars };
                    for p in sample.pixels_mut() { p.0.swap(0, 2); }
                    for phase in [Phase::Live, Phase::Review, Phase::SaveFailed, Phase::Saved, Phase::Unavailable, Phase::AccessDenied] {
                        let view = View {
                            phase, filter: Filter::Original, saved: None, open_failed: false,
                            frame: (!matches!(phase, Phase::Unavailable | Phase::AccessDenied)).then(|| std::sync::Arc::new(
                                Frame::from_bgra(640, 360, sample.as_raw().clone(), Filter::Original).unwrap()
                            )),
                        };
                        let camera = UiSnapshot {
                            layout: &camera_layout, booth: &view, tools_sub: ToolsSubTab::Camera, ..shelf_snap
                        };
                        render(&mut renderer, &camera, &mut zones)?;
                        let expected = match phase {
                            Phase::Live => vec![HitZoneId::CameraShutter, HitZoneId::CameraFilter(0), HitZoneId::CameraFilter(5)],
                            Phase::Saved => vec![HitZoneId::CameraStart, HitZoneId::CameraCopy, HitZoneId::CameraOpen],
                            Phase::Review | Phase::SaveFailed => vec![HitZoneId::CameraStart, HitZoneId::CameraCopyImage, HitZoneId::CameraSave],
                            Phase::Unavailable | Phase::AccessDenied => vec![HitZoneId::CameraPermissions, HitZoneId::CameraStart],
                            _ => vec![HitZoneId::CameraStart],
                        };
                        check_controls(&zones, &camera_layout, &expected, 45., 19.);
                        if !notch && muted {
                            preview(&mut renderer, &camera, &mut zones,
                                &format!("camera-{phase:?}"))?;
                        }
                    }
                    for phase in [Phase::Saving, Phase::Saved, Phase::SaveFailed] {
                        let view = View { phase, saved: Some("Pillfer-demo.png".into()), ..Default::default() };
                        let camera = UiSnapshot {
                            layout: &camera_layout, booth: &view, tools_sub: ToolsSubTab::Camera, ..shelf_snap
                        };
                        render(&mut renderer, &camera, &mut zones)?;
                        assert!(zones.iter().all(|z| !matches!(z.id, HitZoneId::CameraSave | HitZoneId::CameraCopyImage | HitZoneId::CameraShutter)));
                        match phase {
                            Phase::Saved => {
                                check_controls(&zones, &camera_layout, &[HitZoneId::CameraStart, HitZoneId::CameraCopy, HitZoneId::CameraOpen], 45., 19.);
                                if !notch && muted { preview(&mut renderer, &camera, &mut zones, "camera-recent")?; }
                            }
                            Phase::Saving => assert!(zones.iter().all(|z| z.id != HitZoneId::CameraStart)),
                            _ => check_controls(&zones, &camera_layout, &[HitZoneId::CameraStart], 45., 19.),
                        }
                    }
                    renderer.clear_camera();
                    assert!(renderer.ui_pass.camera.borrow().is_none());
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
                        &mut renderer,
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
                        &mut renderer,
                        &preedit,
                        &mut zones,
                        "inline-ime",
                    )?;
                    let search = UiSnapshot {
                        tools_sub: ToolsSubTab::Palette,
                        palette: &PaletteState { query: "Mở nhạc mới".into(), ..Default::default() },
                        note_selection: (3, 7),
                        ..selection
                    };
                    render(&mut renderer, &search, &mut zones)?;
                    let field = zones.iter().find(|z| z.id == HitZoneId::NoteInput).unwrap();
                    assert_eq!(renderer.note_position(field.left + 6.), 0);
                    assert_eq!(renderer.note_position(field.right - 7.), 11);
                    preview(&mut renderer, &search, &mut zones, "palette-edit")?;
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
                        &mut renderer,
                        &media_snap,
                        &mut zones,
                        "player",
                    )?;
                    use island_core::audio_output::{AudioOutput, OutputKind, OutputPanel};
                    let mut outputs = OutputPanel::default();
                    for (index, (name, kind)) in [("Speakers", OutputKind::Speakers), ("Studio Headphones", OutputKind::Headphones)].into_iter().enumerate() {
                        outputs.devices.push(AudioOutput { name: name.into(), kind, id: index.to_string(), container: None, is_default: index == 0 });
                    }
                    let mixer = UiSnapshot {
                        tab: ExpandedTab::AudioMixer, outputs: &outputs,
                        brightness: &BrightnessState { supported: true, level: 64 },
                        audio: &AudioState {
                            master_volume: 0.9,
                            sessions: vec![AppAudioSession { pid: 42, name: "Microsoft Edge".into(), volume: 0.76, muted: false }],
                            ..Default::default()
                        },
                        layout: &PillLayout { height: 224., ..base },
                        ..media_snap
                    };
                    render(&mut renderer, &mixer, &mut zones)?;
                    check_controls(&zones, mixer.layout, &[HitZoneId::ChooseOutput(0, 0), HitZoneId::ChooseOutput(1, 0)], 120., 25.);
                    assert!(!zones.iter().any(|z| z.id == HitZoneId::TabAgents));
                    preview(&mut renderer, &mixer, &mut zones, "outputs")?;
                    let opt_in = UiSnapshot {
                        config: &Config { agent_enabled: true, ..config.clone() },
                        tab: ExpandedTab::Agents,
                        ..mixer
                    };
                    render(&mut renderer, &opt_in, &mut zones)?;
                    assert!(zones.iter().any(|z| z.id == HitZoneId::TabAgents));
                    let mut switched = OutputPanel::default();
                    let mut next = outputs.devices.clone();
                    next[0].is_default = false;
                    next[1].is_default = true;
                    switched.update(next);
                    switched.feedback = Some((true, format!("{} · Studio Headphones", vi.t("audio_changed")), 2.6));
                    let switched_snap = UiSnapshot { outputs: &switched, ..mixer };
                    render(&mut renderer, &switched_snap, &mut zones)?;
                    assert!(zones.iter().any(|z| z.id == HitZoneId::ChooseOutput(1, switched.revision())));
                    preview(&mut renderer, &switched_snap, &mut zones, "outputs-headphones")?;
                    let mut wireless = OutputPanel::default();
                    for (index, (name, kind)) in [("Studio Air", OutputKind::Bluetooth), ("HDMI 2", OutputKind::Display), ("USB DAC", OutputKind::Other)].into_iter().enumerate() {
                        wireless.devices.push(AudioOutput { name: name.into(), kind, id: index.to_string(), container: None, is_default: index == 0 });
                    }
                    let battery = BatteryState {
                        bluetooth: vec![BtDeviceBattery { container: None, name: "Studio Air".into(), percent: 78 }],
                        ..Default::default()
                    };
                    let devices = UiSnapshot { outputs: &wireless, battery: &battery, ..mixer };
                    render(&mut renderer, &devices, &mut zones)?;
                    check_controls(&zones, devices.layout, &[HitZoneId::ChooseOutput(0, 0), HitZoneId::ChooseOutput(1, 0), HitZoneId::NextOutputs], 30., 24.);
                    preview(&mut renderer, &devices, &mut zones, "outputs-wireless")?;
                    wireless.next_page();
                    let last_page = UiSnapshot { outputs: &wireless, ..mixer };
                    render(&mut renderer, &last_page, &mut zones)?;
                    assert!(zones.iter().any(|z| z.id == HitZoneId::ChooseOutput(2, wireless.revision())));
                    preview(&mut renderer, &last_page, &mut zones, "outputs-other")?;
                    let shelf_snap = UiSnapshot {
                        tab: ExpandedTab::Tools,
                        tools_sub: ToolsSubTab::Shelf,
                        shelf: &[],
                        ..media_snap
                    };
                    preview(
                        &mut renderer,
                        &shelf_snap,
                        &mut zones,
                        "shelf",
                    )?;
                    let files = ["Bản A", "Bản B"].map(|folder| ShelfItem {
                        id: if folder == "Bản A" { 1 } else { 2 },
                        name: "demo.wav".into(),
                        path: format!(r"C:\Nhạc\{folder}\demo.wav"),
                        size_bytes: 1_250_000,
                    });
                    let populated = PillLayout { height: base.height + 24., top_y: 12., ..base };
                    let duplicates = UiSnapshot {
                        layout: &populated, shelf: &files, selected_files: &[1, 2], ..shelf_snap
                    };
                    render(&mut renderer, &duplicates, &mut zones)?;
                    check_controls(&zones, &populated, &[HitZoneId::ShelfRow(1), HitZoneId::ShelfRow(2)], 160., 20.);
                    if !notch {
                        preview(&mut renderer, &duplicates, &mut zones, "shelf-duplicates")?;
                    }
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
                let volume_layout = PillLayout {
                    width: if expanded { time_layout.width } else { 200.0 },
                    height: time_layout.height + if expanded { crate::ui_pass::VOLUME_FOOTER_HEIGHT } else { 0.0 },
                    top_y: 12.0,
                    ..time_layout
                };
                let volume = UiSnapshot {
                    audio: &AudioState { master_volume: 1.0, master_muted: muted, ..Default::default() },
                    layout: &volume_layout,
                    volume_hud_alpha: 1.0,
                    shelf: &[],
                    mic_muted: None,
                    privacy: &Default::default(),
                    caffeine: None,
                    stopwatch_running: false,
                    notes: &Default::default(),
                    ..clock_snap
                };
                render(&mut renderer, &volume, &mut zones)?;
                if expanded {
                    let watch = zones.iter().find(|zone| zone.id == HitZoneId::WatchToggle).unwrap();
                    assert!(watch.bottom <= volume_layout.top_y + time_layout.height);
                }
                if !notch {
                    let name = format!("volume-{}-{}", if expanded { "focus" } else { "pill" },
                        if muted { "muted" } else { "full" });
                    preview(&mut renderer, &volume, &mut zones, &name)?;
                }
                if !expanded && !muted {
                    for (name, percent, charging) in [("desktop", None, false), ("low", Some(12), false), ("charging", Some(100), true)] {
                        let idle = UiSnapshot {
                            mode: IslandMode::Idle,
                            compact_t: 0.,
                            media: &Default::default(),
                            layout: &PillLayout { width: if notch { 138. } else { 126. }, height: 26., ..volume_layout },
                            battery: &BatteryState {
                                has_battery: percent.is_some(),
                                percent: percent.unwrap_or(0),
                                charging,
                                ..Default::default()
                            },
                            volume_hud_alpha: 0.,
                            ..volume
                        };
                        render(&mut renderer, &idle, &mut zones)?;
                        if name == "charging" {
                            let stats = hardware::Stats {cpu:Some(23.),gpu:Some(8.),memory:Some((10,16)),..Default::default()};
                            let quick = UiSnapshot {quick_stats:Some(&stats),quick_open:true,
                                layout:&PillLayout {width:412.,height:94.,corner_radius:if notch {15.} else {23.},..volume_layout},..idle};
                            render(&mut renderer,&quick,&mut zones)?;
                            check_controls(&zones,quick.layout,&quick::Tool::ALL.map(HitZoneId::Quick),44.,32.);
                            preview(&mut renderer,&quick,&mut zones,"quick-bar")?;
                            let mut custom = config.clone();
                            custom.quick_tools = vec![quick::Tool::Settings, quick::Tool::Hardware];
                            let pinned = UiSnapshot { config:&custom, layout:&PillLayout{width:220., ..*quick.layout},..quick };
                            render(&mut renderer,&pinned,&mut zones)?;
                            check_controls(&zones,pinned.layout,&custom.quick_tools.iter().copied().map(HitZoneId::Quick).collect::<Vec<_>>(),44.,32.);
                            assert!(zones.iter().all(|z| z.id != HitZoneId::Quick(quick::Tool::Camera)));
                            preview(&mut renderer,&pinned,&mut zones,"quick-pinned")?;
                            let song = UiSnapshot {
                                media: &MediaState { active: true, playing: true, title: "Night Drive".into(), artist: "Pillfer".into(), ..Default::default() },
                                mode: IslandMode::Compact, compact_t: 1., ..quick
                            };
                            render(&mut renderer, &song, &mut zones)?;
                            check_controls(&zones, song.layout, &quick::Tool::ALL.map(HitZoneId::Quick), 44., 32.);
                            preview(&mut renderer, &song, &mut zones, "quick-music")?;
                            let drop = UiSnapshot { drop_count: 2, ..quick };
                            render(&mut renderer, &drop, &mut zones)?;
                            assert!(zones.iter().all(|z| !matches!(z.id, HitZoneId::Quick(_))));
                            let priority = UiSnapshot {volume_hud_alpha:1.,..quick};
                            render(&mut renderer,&priority,&mut zones)?;
                            assert!(zones.iter().all(|z| !matches!(z.id, HitZoneId::Quick(_))));
                        }
                        if !notch {
                            preview(&mut renderer, &idle, &mut zones, &format!("idle-{name}"))?;
                        }
                    }
                    let playing = UiSnapshot {
                        media: &MediaState { active: true, playing: true, ..Default::default() },
                        layout: &volume_layout,
                        volume_hud_alpha: 1.0,
                        ..snap
                    };
                    render(&mut renderer, &playing, &mut zones)?;
                    assert!(zones.iter().all(|zone| zone.id == HitZoneId::IslandBody));
                    if !notch {
                        preview(&mut renderer, &playing, &mut zones, "volume-playing")?;
                    }
                    for level in [0.0, 0.22, 0.56] {
                        let middle = UiSnapshot {
                            audio: &AudioState { master_volume: level, ..Default::default() },
                            ..volume
                        };
                        render(&mut renderer, &middle, &mut zones)?;
                        if !notch {
                            let name = format!("volume-{}", (level * 100.0) as u32);
                            preview(&mut renderer, &middle, &mut zones, &name)?;
                        }
                    }
                }
                if expanded {
                    let tray = PillLayout { width: 244., height: 46., top_y: 12., ..layout };
                    let ready = UiSnapshot { layout: &tray, drop_count: 4, ..snap };
                    render(&mut renderer, &ready, &mut zones)?;
                    assert!(zones.is_empty());
                    if !muted {
                        preview(&mut renderer, &ready, &mut zones, "file-ready")?;
                        let held = UiSnapshot {
                            layout: &PillLayout { width: 166., height: 28., corner_radius: 14., ..tray },
                            shelf: &[snap.shelf[0].clone(), snap.shelf[0].clone(), snap.shelf[0].clone(), snap.shelf[0].clone()],
                            mode: IslandMode::Idle, expand_t: 0., compact_t: 0.,
                            privacy: &Default::default(), mic_muted: None, caffeine: None,
                            media: &Default::default(), ..snap
                        };
                        render(&mut renderer, &held, &mut zones)?;
                        assert!(zones.iter().any(|z| z.id == HitZoneId::ToolsSubShelf));
                        preview(&mut renderer, &held, &mut zones, "file-badge")?;
                    }
                    let mut anim = island_core::shelf::SuctionAnimState::new([tray.center_x - 70., 23.], 4);
                    for _ in 0..3 { anim.step(0.05); }
                    let flight = UiSnapshot { layout: &tray, suction: Some(anim), ..snap };
                    render(&mut renderer, &flight, &mut zones)?;
                    assert!(zones.is_empty());
                    if !muted {
                        preview(&mut renderer, &flight, &mut zones, "file-flight")?;
                    }
                    for _ in 0..3 { anim.step(0.05); }
                    let squash = anim.squash();
                    let compressed = PillLayout {
                        width: tray.width / (1. - squash),
                        height: tray.height * (1. - squash),
                        ..tray
                    };
                    let impact = UiSnapshot { layout: &compressed, suction: Some(anim), ..flight };
                    render(&mut renderer, &impact, &mut zones)?;
                    assert!(zones.is_empty());
                    if !muted {
                        preview(&mut renderer, &impact, &mut zones, "file-impact")?;
                    }
                }
                if expanded && !notch {
                    let focus_layout = PillLayout { top_y: 12.0, ..time_layout };
                    let focus_locale = island_core::i18n::Locale::load("vi", 0);
                    let focus_preview = UiSnapshot { layout: &focus_layout, locale: &focus_locale, ..clock_snap };
                    let name = if muted { "focus-obsidian" } else { "focus-glass" };
                    preview(&mut renderer, &focus_preview, &mut zones, name)?;
                    let vi = island_core::i18n::Locale::load("vi", 0);
                    let notice = island_core::notification::Notice {
                        id: 93,
                        app_id: island_core::notification::PILLFER_UPDATE_APP_ID.into(),
                        app: "Pillfer".into(),
                        title: vi.t("update_current").into(),
                        body: String::new(),
                        meeting_url: None,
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
                    preview(&mut renderer, &notice_snap, &mut zones, name)?;
                    let message = island_core::notification::Notice {
                        app_id: "sample".into(), app: "Lịch".into(), title: "Họp nhóm · 09:30".into(),
                        body: "Mở liên kết họp".into(), ..notice.clone()
                    };
                    let message_snap = UiSnapshot { notice: Some(&message), ..notice_snap };
                    preview(&mut renderer, &message_snap, &mut zones, "meeting")?;
                    let footer_layout = PillLayout {
                        height: time_layout.height + crate::ui_pass::UPDATE_FOOTER_HEIGHT,
                        top_y: 12.0,
                        ..time_layout
                    };
                    let footer_snap = UiSnapshot {
                        expanded_update: Some(&notice),
                        layout: &footer_layout,
                        locale: &vi,
                        ..clock_snap
                    };
                    render(&mut renderer, &footer_snap, &mut zones)?;
                    let close = zones.iter().find(|zone| zone.id == HitZoneId::DismissNotification(93)).unwrap();
                    let watch = zones.iter().find(|zone| zone.id == HitZoneId::WatchToggle).unwrap();
                    assert!(close.top > watch.bottom);
                    let name = if muted { "update-expanded-obsidian" } else { "update-expanded-glass" };
                    preview(&mut renderer, &footer_snap, &mut zones, name)?;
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
    assert_eq!(presented, 186);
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
    renderer: &mut crate::Renderer,
    snap: &UiSnapshot<'_>,
    zones: &mut Vec<HitZone>,
    name: &str,
) -> Result<()> {
    if std::env::var_os("PILLFER_PREVIEW_DIR").is_none() {
        return Ok(());
    }
    use windows::Win32::Graphics::Direct2D::*;
    let device = &renderer.dcomp;
    let ctx = &device.d2d_ctx;
    let layout = snap.layout;
    let left = layout.center_x - layout.width / 2.;
    let top = layout.top_y;
    let blend = if snap.config.material_mode == MaterialMode::Obsidian { 1. } else { 0. };
    // Use the app's own shader over the generated test backdrop. No desktop capture.
    renderer.glass_pass.render(&device.d3d_ctx, device.backbuffer_rtv.as_ref().unwrap(),
        device.phys_w, device.phys_h, device.dpi_scale, layout, snap.config, blend, snap.cursor_xy,
        0., [0.35, 0.72, 1.], 0.18, snap.drop_opacity, snap.yield_fade, snap.time_sec,
        [if snap.drop_count > 0 { 1. } else { 0. }, snap.suction.map_or(1., |anim| anim.ripple()), 0., 0.],
        renderer.backdrop_gpu.as_ref());
    renderer.ui_pass.render(&device.d2d_factory, ctx, snap, zones)?;
    if let Some(dir) = std::env::var_os("PILLFER_PREVIEW_DIR") {
        let suffix = if layout.notch_blend > 0.5 { "-notch" } else { "" };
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
                let a = *p.add(3);
                let straight = |v: u8| if a == 0 { 0 } else {
                    ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                };
                *pixel = image::Rgba([straight(*p.add(2)), straight(*p.add(1)), straight(*p), a]);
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
                .save(std::path::PathBuf::from(dir).join(format!("{name}{suffix}.png")))?;
        }
    }
    device.present()
}
