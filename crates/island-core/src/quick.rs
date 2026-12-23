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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Brightness,
    Volume,
    Hardware,
}

impl Edge {
    pub fn width(self) -> f32 {
        match self {
            Self::Hardware => 244.,
            _ => 72.,
        }
    }

    /// The satellite is visual only. Win32 keeps the original body for input.
    pub fn droplet(self, body: &crate::PillLayout, progress: f32) -> crate::PillLayout {
        self.droplet_with_velocity(body, progress, 0.)
    }

    fn droplet_with_velocity(self, body: &crate::PillLayout, progress: f32, velocity: f32) -> crate::PillLayout {
        let t = progress.clamp(0., 1.);
        let mut l = *body;
        let cx = body.center_x + body.reach_x;
        let top = body.top_y + body.reach_y;
        let r = 13. * (t * 1.7).min(1.).sqrt();
        let spread = ((t - 0.38) / 0.62).clamp(0., 1.);
        let span = (self.width() * 0.5 - 13.) * spread * spread * (3. - 2. * spread);
        // Preserve the nominal capsule area when the spring's velocity
        // stretches it along the direction of movement. The droplet's nominal
        // area still grows from zero to the space needed for its content.
        let area = std::f32::consts::PI * r * r + 4. * r * span;
        let speed = (velocity.abs() * 0.025).min(0.13);
        let scale = if self == Self::Hardware { 1. + speed } else { 1. - speed };
        let r = (r * scale).min((area / std::f32::consts::PI).sqrt());
        let span = if r > 0. { ((area - std::f32::consts::PI * r * r) / (4. * r)).max(0.) } else { 0. };
        let gap = -17. + 24. * t;
        l.sub_radius = r;
        l.sub_half_span = span;
        l.metaball_k = 16. - 6. * t;
        if self == Self::Hardware {
            l.sub_center_x = cx;
            l.sub_center_y = top + body.height + r + gap;
        } else {
            let sign = if self == Self::Brightness { -1. } else { 1. };
            l.sub_center_x = cx + sign * (body.width * 0.5 + gap + r + span + 3. * body.notch_blend * t);
            l.sub_center_y = top + body.height * 0.5;
        }
        l
    }

    /// Only called inside the presented shape. Corners belong to the sides.
    pub fn at(layout: &crate::PillLayout, [x, y]: [f32; 2]) -> Option<Self> {
        let dx = x - layout.center_x - layout.reach_x;
        let bottom = layout.top_y + layout.reach_y + layout.height;
        if dx.abs() > layout.width * 0.5 || y > bottom || y < bottom - layout.height {
            return None;
        }
        if dx.abs() >= layout.width * 0.5 - 22. {
            Some(if dx < 0. { Self::Brightness } else { Self::Volume })
        } else if y >= bottom - 6. {
            Some(Self::Hardware)
        } else {
            None
        }
    }
}

pub struct EdgeMotion {
    pub side: Option<Edge>,
    spring: crate::Spring,
}

impl Default for EdgeMotion {
    fn default() -> Self {
        Self { side: None, spring: crate::Spring::metaball(0.) }
    }
}

impl EdgeMotion {
    pub fn progress(&self) -> f32 { self.spring.value / 100. }

    pub fn layout(&self, body: &crate::PillLayout) -> crate::PillLayout {
        self.side.map_or(*body, |side| {
            side.droplet_with_velocity(body, self.progress(), self.spring.velocity / 100.)
        })
    }

    pub fn step(&mut self, target: Option<Edge>, dt: f32) -> bool {
        if self.side.is_none() { self.side = target; }
        let opening = target.is_some() && target == self.side;
        if opening {
            self.spring.set_preset(310., 27.);
        } else {
            self.spring.set_preset(440., 32.);
        }
        self.spring.set_target(if opening { 100. } else { 0. });
        let moving = self.spring.step(dt);
        if !opening && self.spring.value <= 0.1 {
            self.spring.snap(0.);
            self.side = target;
            return target.is_some();
        }
        moving
    }
}

#[test]
fn velocity_deformation_preserves_capsule_area_and_gap() {
    let body = crate::PillLayout::default();
    let area = |l: crate::PillLayout| std::f32::consts::PI * l.sub_radius.powi(2)
        + 4. * l.sub_radius * l.sub_half_span;
    for side in [Edge::Brightness, Edge::Volume, Edge::Hardware] {
        for i in 0..=100 {
            let progress = i as f32 / 100.;
            let nominal = side.droplet(&body, progress);
            for speed in [-10., -5., 0., 5., 10.] {
                let stretched = side.droplet_with_velocity(&body, progress, speed);
                assert!((area(nominal) - area(stretched)).abs() < 0.005);
                assert!(stretched.sub_radius.is_finite() && stretched.sub_half_span >= 0.);
            }
        }
    }
}

#[test]
fn droplet_detaches_rejoins_and_switches_sides() {
    use crate::geometry::sdf_island;
    for side in [Edge::Brightness, Edge::Volume, Edge::Hardware] {
        let body = crate::PillLayout::default();
        let mut motion = EdgeMotion::default();
        for _ in 0..120 { motion.step(Some(side), 1. / 120.); }
        assert_eq!(motion.side, Some(side));
        assert!(motion.progress() > 0.99);
        let open = side.droplet(&body, motion.progress());
        assert!(sdf_island(open.sub_center_x, open.sub_center_y, &open) < 0.);
        assert!(sdf_island(open.sub_center_x, open.sub_center_y, &body) > 0.);
        let other = if side == Edge::Volume { Edge::Brightness } else { Edge::Volume };
        motion.step(Some(other), 1. / 120.);
        assert_eq!(motion.side, Some(side));
        for _ in 0..240 { motion.step(Some(other), 1. / 120.); }
        assert_eq!(motion.side, Some(other));
        assert!(motion.progress() > 0.99);
        for _ in 0..120 { motion.step(None, 1. / 120.); }
        assert_eq!(motion.side, None);
        assert_eq!(motion.progress(), 0.);
    }
}

#[derive(Default, Clone)]
pub struct EdgeHover {
    candidate: Option<(Edge, Instant, [f32; 2])>,
    active: Option<Edge>,
}

impl EdgeHover {
    pub fn update(&mut self, now: Instant, layout: &crate::PillLayout, pointer: Option<[f32; 2]>) -> Option<Edge> {
        let Some(point) = pointer else {
            *self = Self::default();
            return None;
        };
        // Expansion moves the boundary. Keep the original pointer inside its
        // control until it heads back towards the centre or leaves the island.
        if let Some((edge, since, origin)) = self.candidate {
            let stays = match edge {
                Edge::Brightness => point[0] <= origin[0] + 10.,
                Edge::Volume => point[0] >= origin[0] - 10.,
                Edge::Hardware => point[1] >= origin[1] - 4.
                    && (point[0] - layout.center_x - layout.reach_x).abs() < layout.width * 0.5 - 22.,
            };
            let still = (point[0] - origin[0]).hypot(point[1] - origin[1]) <= 6.;
            if stays && (self.active.is_some() || still) {
                if now.duration_since(since) >= Duration::from_millis(200) {
                    self.active = Some(edge);
                }
                return self.active;
            }
        }
        self.active = None;
        self.candidate = Edge::at(layout, point).map(|edge| (edge, now, point));
        self.active
    }

    /// Resolve a queued wheel event against the same anchor as the preview,
    /// without advancing the actual hover timer.
    pub fn wheel_edge(&self, layout: &crate::PillLayout, point: [f32; 2]) -> Option<Edge> {
        let mut probe = self.clone();
        probe.update(Instant::now(), layout, Some(point));
        probe.target()
    }

    pub fn target(&self) -> Option<Edge> {
        self.candidate.map(|(edge, _, _)| edge)
    }
}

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
    pub fn is_open(&self) -> bool { self.open }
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
fn corners_and_hover_growth_keep_the_original_edge() {
    let now = Instant::now();
    let layout = crate::PillLayout {
        center_x: 380., top_y: 4., width: 126., height: 28.,
        reach_x: 2., reach_y: 1., ..Default::default()
    };
    let grown = crate::PillLayout { width: 136., height: 30., ..layout };
    for (point, edge) in [
        ([339., 31.], Edge::Brightness),
        ([425., 31.], Edge::Volume),
        ([382., 28.], Edge::Hardware),
    ] {
        let mut hover = EdgeHover::default();
        assert_eq!(Edge::at(&layout, point), Some(edge));
        hover.update(now, &layout, Some(point));
        assert_ne!(Edge::at(&grown, point), Some(edge));
        assert_eq!(hover.wheel_edge(&grown, point), Some(edge));
        assert_eq!(hover.wheel_edge(&grown, [382., 18.]), None);
        assert_eq!(hover.update(now + Duration::from_millis(210), &grown, Some(point)), Some(edge));
    }
    assert_eq!(Edge::at(&layout, [460., 20.]), None);
}

#[test]
fn edge_controls_stay_under_the_pointer_when_the_island_grows() {
    let now = Instant::now();
    for width in [126., 138., 194., 212.] {
        let layout = crate::PillLayout { center_x: 380., top_y: 4., width, height: 28., ..Default::default() };
        for (point, edge) in [
            ([380. - width * 0.5 + 12., 18.], Edge::Brightness),
            ([380. + width * 0.5 - 12., 18.], Edge::Volume),
            ([380., 30.], Edge::Hardware),
        ] {
            let mut hover = EdgeHover::default();
            assert_eq!(hover.update(now, &layout, Some(point)), None);
            assert!(hover.target().is_some());
            assert_eq!(hover.update(now + Duration::from_millis(199), &layout, Some(point)), None);
            assert_eq!(hover.update(now + Duration::from_millis(200), &layout, Some(point)), Some(edge));
            let expanded = crate::PillLayout { width: width + 10., height: 30., ..layout };
            assert_eq!(hover.update(now + Duration::from_millis(500), &expanded, Some(point)), Some(edge));
            assert_eq!(hover.update(now + Duration::from_millis(550), &expanded, Some([380., 18.])), None);
            assert!(hover.target().is_none());
            hover.update(now + Duration::from_millis(600), &layout, Some(point));
            assert_eq!(hover.update(now + Duration::from_millis(790), &layout, None), None);
            assert!(hover.target().is_none());
        }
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
