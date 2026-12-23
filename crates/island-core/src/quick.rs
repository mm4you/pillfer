use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    Hardware,
    Audio,
    Camera,
    Clipboard,
    Settings,
    Focus,
}

impl Tool {
    /// Quick actions always start at the root, even after leaving a settings subpage.
    pub fn destination(self, previous: crate::ToolsSubTab) -> (
        crate::ExpandedTab, crate::ToolsSubTab, crate::geometry::SettingsPage,
    ) {
        use crate::{ExpandedTab, ToolsSubTab, geometry::SettingsPage};
        let (tab, sub) = match self {
            Self::Hardware | Self::Settings => (ExpandedTab::System, previous),
            Self::Audio => (ExpandedTab::AudioMixer, previous),
            Self::Camera => (ExpandedTab::Tools, ToolsSubTab::Camera),
            Self::Clipboard => (ExpandedTab::Tools, ToolsSubTab::Clips),
            Self::Focus => (ExpandedTab::Tools, ToolsSubTab::Focus),
        };
        (tab, sub, SettingsPage::Home)
    }

    pub const DEFAULTS: [Self; 5] = [
        Self::Hardware,
        Self::Audio,
        Self::Camera,
        Self::Clipboard,
        Self::Settings,
    ];
    pub const ALL: [Self; 6] = [
        Self::Hardware, Self::Audio, Self::Camera, Self::Clipboard, Self::Settings, Self::Focus,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Hardware => "quick_hardware",
            Self::Audio => "audio_device",
            Self::Camera => "camera",
            Self::Clipboard => "clips",
            Self::Settings => "quick_settings",
            Self::Focus => "focus",
        }
    }
    pub fn width(self) -> f32 {
        if self == Self::Hardware { 136. } else { 64. }
    }
}

pub const ROW_HEIGHT: f32 = 94.;
pub const HEADER_HEIGHT: f32 = 32.;

pub fn row_width(tools: &[Tool]) -> f32 {
    tools.iter().map(|tool| tool.width()).sum::<f32>() + 20.
}

pub fn open_row(width: &mut crate::Spring, height: &mut crate::Spring, target_width: f32) {
    for spring in [&mut *width, &mut *height] {
        spring.set_preset(720., 40.);
    }
    width.set_target(target_width);
    height.set_target(ROW_HEIGHT);
}

#[derive(Default)]
pub struct Hover {
    entered: Option<(Instant, [f32; 2])>,
    left: Option<Instant>,
    open: bool,
}
impl Hover {
    const LEAVE_GRACE: Duration = Duration::from_millis(140);

    /// The row can still be expanding when the pointer heads for an outer
    /// button. This only inhibits tab avoidance, never extends the hit mask.
    pub fn approaching_row(&self, inside: bool, dx: f32, dy: f32, target_width: f32) -> bool {
        self.open && (inside || (26.0..=ROW_HEIGHT).contains(&dy) && dx.abs() <= target_width * 0.5)
    }

    pub fn update(&mut self, now: Instant, eligible: bool, pointer: Option<[f32; 2]>, pressed: bool) -> bool {
        // A delayed frame may first observe the pointer back inside. Expire
        // the previous hover before deciding whether a press can keep it open.
        if self.left.is_some_and(|left| now.duration_since(left) >= Self::LEAVE_GRACE) {
            *self = Self::default();
        }
        if !eligible || (pressed && !self.open) {
            *self = Self::default();
        } else if let Some(point) = pointer {
            self.left = None;
            if !self.open {
                let (start, anchor) = *self.entered.get_or_insert((now, point));
                // Measure from the dwell origin, not the last sample. A slow
                // sweep can cross the entire island in sub-DIP increments.
                let dx = point[0] - anchor[0];
                let dy = point[1] - anchor[1];
                if dx * dx + dy * dy > 8.0 * 8.0 {
                    self.entered = Some((now, point));
                } else {
                    self.open = now.duration_since(start) >= Duration::from_millis(280);
                }
            }
        } else if self.open {
            self.left.get_or_insert(now);
        } else {
            *self = Self::default();
        }
        self.open
    }
}

#[test]
fn late_reentry_during_drag_needs_a_new_dwell_after_release() {
    let mut bar = Hover::default();
    let base = Instant::now();
    let mut at = |ms, inside: bool, pressed| {
        bar.update(base + Duration::from_millis(ms), true, inside.then_some([380., 26.]), pressed)
    };
    assert!(!at(0, true, false));
    assert!(at(280, true, false));
    assert!(at(300, false, false));
    // No intermediate frame outside before the drag returns at the deadline.
    assert!(!at(440, true, true));
    assert!(!at(800, true, true));
    assert!(!at(810, true, false));
    assert!(!at(1089, true, false));
    assert!(at(1090, true, false));
    assert!(at(1100, false, false));
    assert!(at(1239, true, false));
}

#[test]
fn hover_ignores_passes_and_yields_immediately_to_overlays() {
    let mut bar = Hover::default();
    let base = Instant::now();
    let mut at = |ms, eligible, inside: bool, pressed| {
        bar.update(base + Duration::from_millis(ms), eligible, inside.then_some([380., 20.]), pressed)
    };
    assert!(!at(0, true, true, false));
    assert!(!at(230, true, true, false));
    assert!(!at(250, true, false, false));
    assert!(!at(300, true, true, false));
    assert!(!at(580, true, true, true));
    assert!(!at(600, true, true, false));
    assert!(at(880, true, true, false));
    assert!(at(920, true, false, false));
    assert!(at(990, true, true, true));
    assert!(!at(995, false, true, false));
    assert!(!at(1000, true, true, false));
    assert!(at(1290, true, true, false));
    assert!(at(1300, true, false, false));
    assert!(!at(1450, true, false, false));
}

#[test]
fn slow_crossing_is_not_a_dwell_and_open_buttons_can_be_reached_diagonally() {
    for dpi in [1.0_f32, 1.25, 1.5, 2.0] {
        let mut bar = Hover::default();
        let start = Instant::now();
        let point = |x: f32, y: f32| Some([(x * dpi).round() / dpi, (y * dpi).round() / dpi]);
        for i in 0..=200 {
            assert!(!bar.update(start + Duration::from_millis(i * 5), true,
                point(330. + i as f32 * 0.5, 20.), false));
        }
        let now = start + Duration::from_millis(1010);
        assert!(!bar.update(now, true, point(430., 20.), false));
        assert!(bar.update(now + Duration::from_millis(280), true, point(427., 21.), false));
        assert!(bar.approaching_row(false, 165., 38., 412.));
        assert!(!bar.approaching_row(false, 215., 38., 412.));
        assert!(!bar.approaching_row(false, 165., 12., 412.));
        assert!(bar.update(now + Duration::from_millis(295), true, None, false));
        assert!(bar.update(now + Duration::from_millis(410), true, point(550., 64.), true));
        assert!(!bar.update(now + Duration::from_millis(420), false, None, false));
        assert!(!bar.approaching_row(true, 0., 20., 412.));
    }
}
