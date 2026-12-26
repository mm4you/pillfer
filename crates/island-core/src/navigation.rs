use crate::{HitZone, HitZoneId};

fn button(id: HitZoneId) -> bool {
    use HitZoneId::*;
    // Only controls with a stable identity. Live lists indexed by position
    // and permission prompts have their own input semantics.
    matches!(
        id,
        TabMedia
            | TabTools
            | TabMixer
            | TabSystem
            | TabAgents
            | CollapseButton
            | ToolsSubShelf
            | ToolsSubClips
            | ToolsSubNotes
            | ToolsSubFocus
            | ToolsCamera
            | TriggerOcr
            | NoteInput
            | NoteType
            | NoteSave
            | NoteUndo
            | ToolsPage(_)
            | CameraStart
            | CameraShutter
            | CameraSave
            | CameraCopy
            | CameraCopyImage
            | CameraOpen
            | CameraRecover
            | CameraFilter(_)
            | CameraPermissions
            | MediaPrev
            | MediaNext
            | MediaToggle
            | MasterMute
            | AppMute(_)
            | MasterVolumeBar
            | BrightnessBar
            | AppVolumeBar(_)
            | ChooseOutput(..)
            | NextOutputs
            | NextAudioApps
            | WatchToggle
            | WatchReset
            | PomodoroToggle
            | PomodoroReset
            | PomodoroAdjust(_)
            | PomodoroPreset(_)
            | ShelfAddFile
            | ShelfRemember
            | ShelfRow(_)
            | ShelfCopyFile(_)
            | ShelfOpen(_)
            | ShelfRemove(_)
            | ShelfCopyPaths
            | ShelfOpenFolder
            | ShelfZip
            | ShelfImage(_)
            | ShelfQr
            | ShelfClear
            | CloseQr
            | Hardware
            | HardwareNext
            | Settings(_)
            | ToggleStartup
            | PaletteShortcut
            | OcrShortcut
            | QuickPin(_)
            | Theme(_)
            | FollowCursor
            | CycleLanguage
            | ToggleShape
            | ToggleMaterial
            | ToggleLiveCapture
            | ToggleAutoHide
            | ToggleVinyl
            | MicMute(_)
            | Caffeine
            | CaffeineDuration(_)
    )
}

#[derive(Default)]
pub struct Navigation(pub Option<HitZoneId>);

impl Navigation {
    pub fn advance(&mut self, zones: &[HitZone], reverse: bool, editing: bool) {
        let mut items: Vec<_> = zones.iter().filter(|z| button(z.id)).collect();
        items.sort_by(|a, b| {
            a.top
                .total_cmp(&b.top)
                .then_with(|| a.left.total_cmp(&b.left))
        });
        if reverse {
            items.reverse();
        }
        let from = self.0.or(editing.then_some(HitZoneId::NoteInput));
        self.0 = items
            .iter()
            .position(|z| Some(z.id) == from)
            .and_then(|i| items.get(i + 1))
            .or_else(|| items.first())
            .map(|z| z.id);
    }

    pub fn selected(&self, zones: &[HitZone]) -> Option<HitZone> {
        let id = self.0?;
        zones.iter().find(|z| z.id == id).copied()
    }
}

#[test]
fn tab_order_wraps_and_never_activates_a_replacement() {
    use HitZoneId::*;
    let zone = |id, left| HitZone {
        id,
        left,
        top: 10.,
        right: left + 30.,
        bottom: 34.,
    };
    let mut nav = Navigation::default();
    let mut zones = [
        zone(CameraSave, 90.),
        zone(IslandBody, 0.),
        zone(CameraCopyImage, 50.),
        zone(CameraStart, 10.),
    ];
    for id in [CameraStart, CameraCopyImage, CameraSave, CameraStart] {
        nav.advance(&zones, false, false);
        assert_eq!(nav.selected(&zones).unwrap().id, id);
    }
    nav.advance(&zones, true, false);
    assert_eq!(nav.0, Some(CameraSave));
    zones[0].id = CameraOpen;
    assert!(nav.selected(&zones).is_none());
    nav.0 = None;
    nav.advance(&[zone(NoteInput, 5.), zone(NoteSave, 50.)], false, true);
    assert_eq!(nav.0, Some(NoteSave));
}
