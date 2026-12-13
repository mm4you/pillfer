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
    let result = (|| -> Result<()> {
        let device = DCompContext::new(hwnd, 950, 425, 1.25)?;
        let mut ui = UiPass::new(&device.dwrite_factory)?;
        let mut zones = Vec::new();
        for notch in [false, true] {
            for expanded in [false, true] {
                for muted in [false, true] {
                    let config = Config {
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
                            (true, true) => 212.,
                            (true, false) => 208.,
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
                        drop_count: 0,
                        suction: None,
                        clips: &[],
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
                    ui.render(&device.d2d_factory, &device.d2d_ctx, &snap, &mut zones)?;
                    device.present()?;
                    let mut expected = vec![HitZoneId::MicMute(Some(muted)), HitZoneId::Caffeine];
                    if expanded {
                        expected.extend([30, 60, 120].map(HitZoneId::CaffeineDuration));
                    } else {
                        expected.push(HitZoneId::ToolsSubShelf);
                    }
                    check_controls(&zones, &layout, &expected, 27., 25.);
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
                        notes: &notes,
                        layout: &notes_layout,
                        ..snap
                    };
                    ui.render(&device.d2d_factory, &device.d2d_ctx, &note_snap, &mut zones)?;
                    device.present()?;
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
                }
            }
        }
        Ok(())
    })();
    unsafe {
        DestroyWindow(hwnd)?;
    }
    result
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
