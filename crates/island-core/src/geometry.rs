use serde::{Deserialize, Serialize};

/// Fixed logical stage dimensions (in DIPs). The OS HWND never resizes mid-animation.
pub const STAGE_W: f32 = 760.0;
pub const STAGE_H: f32 = 340.0;
/// Overscan margin captured around the stage so rim refraction pulls real desktop pixels.
pub const OVERSCAN_PX: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PillLayout {
    pub center_x: f32,
    pub top_y: f32,
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub ear_radius: f32,
    /// 0.0 = Floating Pill, 1.0 = MacBook Notch
    pub notch_blend: f32,
    pub bevel_px: f32,
    /// Secondary metaball bubble (sub_radius <= 0 disables)
    pub sub_center_x: f32,
    pub sub_center_y: f32,
    pub sub_radius: f32,
    pub sub_half_span: f32,
    pub metaball_k: f32,
    /// Top-bezel liquid meniscus bridge strength when dropping in/out (> 0 enables)
    pub ceiling_meniscus_k: f32,
    /// Subtle cursor-driven magnetic edge offset (DIPs)
    pub reach_x: f32,
    pub reach_y: f32,
}

impl Default for PillLayout {
    fn default() -> Self {
        Self {
            center_x: STAGE_W * 0.5,
            top_y: 8.0,
            width: 132.0,
            height: 36.0,
            corner_radius: 18.0,
            ear_radius: 11.0,
            notch_blend: 0.0,
            bevel_px: 18.0,
            sub_center_x: STAGE_W * 0.5 + 90.0,
            sub_center_y: 26.0,
            sub_radius: 0.0,
            sub_half_span: 0.0,
            metaball_k: 18.0,
            ceiling_meniscus_k: 0.0,
            reach_x: 0.0,
            reach_y: 0.0,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SettingsPage {
    #[default]
    Home,
    Appearance,
    General,
    Pins,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HitZoneId {
    IslandBody,
    OpenNotification(u32),
    DismissNotification(u32),
    TabMedia,
    TabTools,
    TabMixer,
    TabAgents,
    TabSystem,
    ToolsPage(i32),
    ToolsSubNotes,
    NoteType,
    NoteInput,
    NoteSave,
    NoteEdit(usize),
    NoteCheck(usize),
    NotePin(usize),
    NoteCopy(usize),
    NoteDelete(usize),
    NoteUndo,
    ToolsSubShelf,
    ToolsCamera,
    CameraStart,
    CameraPermissions,
    CameraShutter,
    CameraSave,
    CameraOpen,
    CameraRecover,
    CameraCopy,
    CameraCopyImage,
    CameraFilter(u8),
    ToolsSubClips,
    ToolsSubFocus,
    TriggerOcr,
    OpenClocks,
    WatchToggle,
    WatchReset,
    PomodoroToggle,
    PomodoroReset,
    PomodoroPreset(u32),
    PomodoroAdjust(i32),
    ShelfAddFile,
    ShelfCopyFile(u64),
    ShelfOpen(u64),
    ShelfRemove(u64),
    ShelfClear,
    ShelfRow(u64),
    ShelfRemember,
    ShelfCopyPaths,
    ShelfOpenFolder,
    ShelfZip,
    ShelfImage(crate::shelf::ImageAction),
    ClipCopy(u64),
    ClipQr(u64),
    ShelfQr,
    CloseQr,
    PaletteItem(usize),
    BrightnessBar,
    MediaPrev,
    MediaToggle,
    MediaNext,
    MediaSeekBar,
    MasterVolumeBar,
    MasterMute,
    AppMute(u32),
    MicMute(Option<bool>),
    Caffeine,
    CaffeineDuration(u16),
    ChooseOutput(usize, u32),
    NextOutputs,
    NextAudioApps,
    AppVolumeBar(u32),
    PermissionAllow,
    PermissionDeny,
    ToggleShape,
    ToggleMaterial,
    ToggleLiveCapture,
    ToggleAutoHide,
    ToggleVinyl,
    ToggleStartup,
    CheckUpdates,
    DeferUpdate,
    SkipUpdate,
    Settings(SettingsPage),
    Theme(crate::config::Theme),
    RefractionBar,
    WidthBar,
    FollowCursor,
    PaletteShortcut,
    OcrShortcut,
    Quick(crate::quick::Tool),
    QuickPin(crate::quick::Tool),
    QuickDrag(crate::quick::Tool),
    Hardware,
    HardwareNext,
    CycleLanguage,
    CollapseButton,
}

#[derive(Debug, Clone, Copy)]
pub struct HitZone {
    pub id: HitZoneId,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl HitZone {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

#[inline]
fn sd_round_box(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let rr = r.min(hx).min(hy).max(0.0);
    let qx = px.abs() - hx + rr;
    let qy = py.abs() - hy + rr;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rr
}

/// Top-docked MacBook-style notch with branchless C1-continuous concave ears flaring into y = top_y.
/// Must stay mathematically identical to `sdMacBookNotchUnclipped` in `liquid_glass.hlsl`.
#[inline]
fn sd_macbook_notch(px: f32, py: f32, cx: f32, top_y: f32, w: f32, h: f32, r_bot: f32, r_ear: f32) -> f32 {
    let hw = (w * 0.5).max(8.0);
    let rb = r_bot.min(hw - 1.0).min(h - 2.0).max(2.0);
    let re = r_ear.min(h * 0.42).max(0.0);

    // Extend body upward above top_y by rb so vertical side walls stay straight up to y = top_y
    let body_hh = (h + rb) * 0.5;
    let body_cy = top_y + (h - rb) * 0.5;
    let d_body = sd_round_box(px - cx, py - body_cy, hw, body_hh, rb);

    let mut d_unclipped = d_body;
    if re > 0.5 {
        let dx = (px - cx).abs();
        let dy = py - top_y;
        let ex = dx - (hw + re);
        let ey = dy - re;
        let d_ear = ex.max(ey).max(re - (ex * ex + ey * ey).sqrt());
        d_unclipped = d_unclipped.min(d_ear);
    }
    d_unclipped
}

#[inline]
fn smin_poly(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.001 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// Analytical Signed Distance Function matching `liquid_glass.hlsl` in logical stage coordinates.
/// Negative = inside glass; 0 = exact edge; positive = outside.
pub fn sdf_island(px: f32, py: f32, layout: &PillLayout) -> f32 {
    let hw = (layout.width * 0.5).max(4.0);
    let hh = (layout.height * 0.5).max(4.0);
    let cx = layout.center_x + layout.reach_x;
    let top = layout.top_y + layout.reach_y;
    let blend = layout.notch_blend.clamp(0., 1.);
    let d_pill = sd_round_box(px - cx, py - (top + hh), hw, hh, layout.corner_radius);
    let d_main = if blend > 0.001 {
        let notch = sd_macbook_notch(px, py, cx, top, layout.width, layout.height,
            layout.corner_radius, layout.ear_radius);
        d_pill + (notch - d_pill) * blend
    } else {
        d_pill
    };

    let d_combined = if layout.sub_radius > 0.5 {
        let dx = ((px - layout.sub_center_x).abs() - layout.sub_half_span).max(0.);
        let dy = py - layout.sub_center_y;
        let d_sub = (dx * dx + dy * dy).sqrt() - layout.sub_radius;
        smin_poly(d_main, d_sub, layout.metaball_k)
    } else {
        d_main
    };

    // The shader clips after blending the body, satellite and top bridge.
    let bridge = layout.ceiling_meniscus_k > 0.1;
    let mut distance = if bridge {
        smin_poly(d_combined, py.max(-6.), layout.ceiling_meniscus_k)
    } else {
        d_combined
    };
    if blend > 0.01 {
        let t = (blend * 2.).min(1.);
        distance = distance.max(-1000. * (1. - t) + (top - py) * t);
    }
    if bridge { distance.max(-py) } else { distance }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdf_pill_and_notch_inside_outside() {
        let pill = PillLayout::default();
        assert!(sdf_island(pill.center_x, pill.top_y + 18.0, &pill) < -10.0);
        assert!(sdf_island(10.0, 10.0, &pill) > 50.0);

        let notch = PillLayout {
            top_y: 0.0,
            notch_blend: 1.0,
            ear_radius: 12.0,
            ..pill
        };
        assert!(sdf_island(notch.center_x, 18.0, &notch) < -10.0);
        // Above top edge must be outside
        assert!(sdf_island(notch.center_x, -2.0, &notch) > 0.0);
        // Inside concave ear flare near top corner
        let ear_px = notch.center_x + notch.width * 0.5 + 3.0;
        assert!(sdf_island(ear_px, 1.0, &notch) < 0.0);
    }

    #[test]
    fn sdf_metaball_merges_when_close() {
        let mut layout = PillLayout::default();
        layout.sub_radius = 18.0;
        layout.sub_center_x = layout.center_x + layout.width * 0.5 + 10.0;
        layout.sub_center_y = layout.top_y + 18.0;
        layout.metaball_k = 20.0;
        // Center of secondary orb is inside
        assert!(sdf_island(layout.sub_center_x, layout.sub_center_y, &layout) < -10.0);
    }
}
