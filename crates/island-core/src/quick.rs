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
}

impl Tool {
    pub const ALL: [Self; 5] = [
        Self::Hardware,
        Self::Audio,
        Self::Camera,
        Self::Clipboard,
        Self::Settings,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Hardware => "quick_hardware",
            Self::Audio => "audio_device",
            Self::Camera => "camera",
            Self::Clipboard => "clips",
            Self::Settings => "quick_settings",
        }
    }
    pub fn width(self) -> f32 {
        if self == Self::Hardware { 136. } else { 64. }
    }
}

#[derive(Default)]
pub struct Hover {
    entered: Option<Instant>,
    left: Option<Instant>,
    open: bool,
}
impl Hover {
    pub fn update(&mut self, now: Instant, eligible: bool, inside: bool, pressed: bool) -> bool {
        if !eligible || (pressed && !self.open) {
            *self = Self::default();
        } else if inside {
            self.left = None;
            let start = *self.entered.get_or_insert(now);
            self.open |= now.duration_since(start) >= Duration::from_millis(280);
        } else if !self.open
            || now.duration_since(*self.left.get_or_insert(now)) >= Duration::from_millis(140)
        {
            *self = Self::default();
        }
        self.open
    }
}

#[test]
fn hover_ignores_passes_and_yields_immediately_to_overlays() {
    let mut bar = Hover::default();
    let base = Instant::now();
    let mut at = |ms, eligible, inside, pressed| {
        bar.update(base + Duration::from_millis(ms), eligible, inside, pressed)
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
