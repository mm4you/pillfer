use super::*;

// Use a virtual 60 Hz clock. WARP's submission time isn't user input latency.
pub(super) fn measure_quick_routes(
    renderer: &mut crate::Renderer,
    base: &UiSnapshot<'_>,
    render: &mut impl FnMut(&mut crate::Renderer, &UiSnapshot<'_>, &mut Vec<HitZone>) -> Result<()>,
) -> Result<usize> {
    use quick::{Hover, Tool};
    use std::time::{Duration, Instant};
    let original = renderer.dcomp.dpi_scale;
    let notch = base.config.shape_mode == ShapeMode::MacBookNotch;
    let mut frames = 0;
    let mut zones = Vec::new();
    let stats = hardware::Stats {
        cpu: Some(20.),
        gpu: Some(15.),
        memory: Some((8, 16)),
        ..Default::default()
    };
    for dpi in [1., 1.5, 2., original] {
        renderer.update_stage_screen_rect(0, 0, dpi, [1920, 1080]);
        let pixel = |v: f32| (v * dpi).round() / dpi;
        for lang in ["vi", "en"] {
            let locale = i18n::Locale::load(lang, 0);
            for playing in [false, true] {
                let media = MediaState {
                    active: playing,
                    playing,
                    title: "Test".into(),
                    ..Default::default()
                };
                let top = if notch { 0. } else { 4. };
                let start = [STAGE_W * 0.5, pixel(18.)];
                let mut hover = Hover::default();
                let now = Instant::now();
                let mut tick = 0;
                let time = |n: usize| now + Duration::from_secs_f64(n as f64 / 60.);
                while !hover.update(time(tick), true, Some(start), false) {
                    tick += 1;
                    assert!(tick < 60);
                }
                let mut w = Spring::apple_open(match (playing, notch) {
                    (true, true) => 222.,
                    (true, false) => 204.,
                    (false, true) => 148.,
                    (false, false) => 136.,
                });
                let mut h = Spring::apple_open(
                    if notch { 30. } else { 28. } + if playing { 2. } else { 0. },
                );
                let target = quick::row_width(&base.config.quick_tools);
                quick::open_row(&mut w, &mut h, target);
                let mut early = 0;
                let mut ready = None;
                for step in 1..=30 {
                    w.step(1. / 60.);
                    h.step(1. / 60.);
                    let layout = PillLayout {
                        width: w.value,
                        height: h.value,
                        top_y: top,
                        corner_radius: if notch { 15. } else { 23. },
                        notch_blend: if notch { 1. } else { 0. },
                        ..Default::default()
                    };
                    let snap = UiSnapshot {
                        mode: if playing {
                            IslandMode::Compact
                        } else {
                            IslandMode::Idle
                        },
                        compact_t: if playing { 1. } else { 0. },
                        media: &media,
                        locale: &locale,
                        layout: &layout,
                        volume_hud_alpha: 0.,
                        quick_open: true,
                        quick_stats: Some(&stats),
                        cursor_xy: start,
                        ..*base
                    };
                    render(renderer, &snap, &mut zones)?;
                    frames += 1;
                    assert_eq!(renderer.dcomp.dpi_scale, dpi);
                    let hit = |x, y| zones.iter().rev().find(|z| z.contains(x, y)).map(|z| z.id);
                    assert_eq!(hit(start[0], start[1]), Some(HitZoneId::IslandBody));
                    let count = zones
                        .iter()
                        .filter(|z| matches!(z.id, HitZoneId::Quick(_)))
                        .count();
                    if count == 0 {
                        if layout.height > 60.
                            && hit(start[0], top + 59.) == Some(HitZoneId::IslandBody)
                        {
                            early += 1;
                        }
                        continue;
                    }
                    ready.get_or_insert(step);
                    assert_eq!(count, Tool::DEFAULTS.len());
                    check_controls(
                        &zones,
                        &layout,
                        &Tool::DEFAULTS.map(HitZoneId::Quick),
                        44.,
                        32.,
                    );
                    for pair in Tool::DEFAULTS.windows(2) {
                        let zone = |tool| {
                            zones
                                .iter()
                                .find(|z| z.id == HitZoneId::Quick(tool))
                                .unwrap()
                        };
                        let gap = pixel((zone(pair[0]).right + zone(pair[1]).left) * 0.5);
                        assert_eq!(hit(gap, top + 59.), None, "gap opened the wrong panel");
                    }
                    let distances = Tool::DEFAULTS.map(|tool| {
                        let id = HitZoneId::Quick(tool);
                        let z = zones.iter().find(|z| z.id == id).unwrap();
                        let x = pixel((z.left + z.right) * 0.5);
                        let y = pixel((z.top + z.bottom) * 0.5);
                        assert!(sdf_island(x + 0.5 / dpi, y + 0.5 / dpi, &layout) <= 0.);
                        assert_eq!(hit(x, y), Some(id));
                        (x - start[0]).hypot(y - start[1]).round() as u32
                    });
                    if Some(step) == ready {
                        // Fork from the earliest usable row, preserving spring velocities.
                        for tool in [Tool::Audio, Tool::Camera, Tool::Clipboard, Tool::Settings] {
                            let button = zones
                                .iter()
                                .find(|z| z.id == HitZoneId::Quick(tool))
                                .unwrap();
                            let click = [
                                pixel((button.left + button.right) * 0.5),
                                pixel((button.top + button.bottom) * 0.5),
                            ];
                            assert_eq!(hit(click[0], click[1]), Some(HitZoneId::Quick(tool)));
                            frames += destination(renderer, &snap, render, tool, click, w, h)?;
                        }
                    }
                    if step == 30 {
                        eprintln!(
                            "routes {notch} {playing} {lang} {dpi} ready={} early={early} dip={distances:?}",
                            (tick + ready.unwrap()) * 1000 / 60
                        );
                    }
                }
                assert_eq!(early, 0, "early press opened the default tab");
                assert!(
                    ready.is_some_and(|step| step <= 8),
                    "shortcut entry too slow"
                );
            }
        }
    }
    Ok(frames)
}

/// Measure UI readiness with fixture data. No device startup or OS command latency.
#[allow(clippy::too_many_arguments)]
fn destination(
    renderer: &mut crate::Renderer,
    base: &UiSnapshot<'_>,
    render: &mut impl FnMut(&mut crate::Renderer, &UiSnapshot<'_>, &mut Vec<HitZone>) -> Result<()>,
    tool: quick::Tool,
    click: [f32; 2],
    mut w: Spring,
    mut h: Spring,
) -> Result<usize> {
    use audio_output::{AudioOutput, OutputKind, OutputPanel};
    use booth::{Filter, Frame, Phase, View};
    use quick::Tool;
    use island_core::geometry::SettingsPage;
    let (tab, tools_sub, settings) = tool.destination(ToolsSubTab::Shelf);
    let (extra, goal) = match tool {
        Tool::Audio => (6., HitZoneId::ChooseOutput(1, 0)),
        Tool::Camera => (104., HitZoneId::CameraShutter),
        Tool::Clipboard => (0., HitZoneId::ClipCopy(42)),
        Tool::Settings => (65., HitZoneId::Hardware),
        _ => unreachable!(),
    };
    let mut outputs = OutputPanel::default();
    for (index, (name, kind)) in [
        ("Speakers", OutputKind::Speakers),
        ("Studio", OutputKind::Headphones),
    ]
    .into_iter()
    .enumerate()
    {
        outputs.devices.push(AudioOutput {
            name: name.into(),
            kind,
            id: index.to_string(),
            container: None,
            is_default: index == 0,
        });
    }
    let booth = View {
        phase: Phase::Live,
        frame: Some(std::sync::Arc::new(
            Frame::from_bgra(16, 9, vec![255; 16 * 9 * 4], Filter::Original).unwrap(),
        )),
        ..Default::default()
    };
    let clips = [ClipEntry {
        id: 42,
        preview: "Sample".into(),
        full_text: "Sample".into(),
        image: None,
    }];
    let notch = base.layout.notch_blend == 1.;
    let dpi = renderer.dcomp.dpi_scale;
    let width = if notch { 404. } else { 392. };
    let preset = if width > w.value {
        (340., 27.)
    } else {
        (420., 34.)
    };
    w.set_preset(preset.0, preset.1);
    h.set_preset(preset.0, preset.1);
    w.set_target(width);
    h.set_target((if notch { 178. } else { 174. }) + extra);
    let mut expansion = Spring::morph(0.);
    expansion.set_target(1.);
    let mut top = Spring::morph(base.layout.top_y);
    top.set_target(if notch { 0. } else { 6. });
    let mut zones = Vec::new();
    let mut first = None;
    let mut overlaps = Vec::new();
    for tick in 1..=18 {
        for spring in [&mut w, &mut h, &mut expansion, &mut top] {
            spring.step(1. / 60.);
        }
        let layout = PillLayout {
            width: w.value,
            height: h.value,
            top_y: top.value,
            corner_radius: if notch { 18. } else { 28. },
            ..*base.layout
        };
        let snap = UiSnapshot {
            mode: IslandMode::Expanded,
            tab,
            tools_sub,
            settings,
            layout: &layout,
            expand_t: expansion.value,
            outputs: &outputs,
            booth: &booth,
            clips: &clips,
            cursor_xy: click,
            quick_open: false,
            quick_stats: None,
            update_version: None,
            ..*base
        };
        render(renderer, &snap, &mut zones)?;
        let hit = |x, y| zones.iter().rev().find(|z| z.contains(x, y)).map(|z| z.id);
        if let Some(id) = hit(click[0], click[1])
            && id != HitZoneId::IslandBody
            && !overlaps.contains(&id)
        {
            overlaps.push(id);
        }
        if tool == Tool::Settings {
            assert_eq!(settings, SettingsPage::Home);
            assert!(!zones.iter().any(|z| matches!(z.id,
                HitZoneId::Theme(_) | HitZoneId::Settings(SettingsPage::Home))));
            if tick == 18 {
                for page in [SettingsPage::Appearance, SettingsPage::General, SettingsPage::Pins] {
                    assert!(zones.iter().any(|z| z.id == HitZoneId::Settings(page)));
                }
            }
        }
        if let Some(zone) = zones.iter().find(|z| z.id == goal) {
            let center = |a: f32, b: f32| ((a + b) * 0.5 * dpi).round() / dpi;
            let x = center(zone.left, zone.right);
            let y = center(zone.top, zone.bottom);
            assert_eq!(hit(x, y), Some(goal));
            assert!(sdf_island(x + 0.5 / dpi, y + 0.5 / dpi, &layout) <= 0.);
            first.get_or_insert(tick);
            if tick == 18 {
                let distance = (x - click[0]).hypot(y - click[1]).round();
                let buttons = zones
                    .iter()
                    .filter(|z| z.id != HitZoneId::IslandBody)
                    .count();
                eprintln!(
                    "destination {tool:?} ready={} buttons={buttons} dip={distance} overlaps={overlaps:?}",
                    first.unwrap() * 1000 / 60
                );
            }
        } else {
            assert!(first.is_none() && tick < 18, "lost {goal:?} at {tick}");
        }
    }
    Ok(18)
}
