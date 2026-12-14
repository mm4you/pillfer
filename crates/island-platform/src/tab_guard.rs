use std::collections::VecDeque;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect};

/// Checks if the current foreground window has a top bar/tab strip occupying the screen edge behind the island.
/// Excludes Desktop (`Progman`/`WorkerW`), Taskbar (`Shell_TrayWnd`), and the island overlay itself.
pub fn has_top_bar_window_under(island_hwnd: HWND, mon_rect: RECT, center_screen_x: i32) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() || fg == island_hwnd {
        return false;
    }
    let mut cls = [0u16; 64];
    let len = unsafe { GetClassNameW(fg, &mut cls) };
    if len > 0 {
        let name = &cls[..len as usize];
        if ["Progman", "WorkerW", "Shell_TrayWnd"]
            .iter()
            .any(|shell_class| name.iter().copied().eq(shell_class.bytes().map(u16::from)))
        {
            return false;
        }
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(fg, &mut r) }.is_err() {
        return false;
    }
    r.top <= mon_rect.top + 48 && r.left < center_screen_x && r.right > center_screen_x
}

/// Smart 4-signal state machine that anticipates browser/IDE tab interaction and retracts the island
/// with instant click-through so top-row tabs are never blocked, while keeping direct vertical island clicks intact.
#[derive(Debug, Default)]
pub struct TabGuard {
    trail: VecDeque<(f32, f32, f32)>,
    dodging: bool,
    corridor_entered_at: Option<f32>,
    corridor_last_at: Option<f32>,
    external_lbutton_drag: bool,
    prev_lbutton_down: bool,
    top_edge_dwell_since: Option<f32>,
    summon_grace_until: f32,
}

impl TabGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enabled_for_drag(configured: bool, file_count: u32) -> bool {
        configured && file_count == 0
    }

    pub fn is_dodging(&self) -> bool {
        self.dodging
    }

    pub fn needs_top_bar(&self, cursor_y: f32, inside_island: bool, enabled: bool) -> bool {
        enabled && (cursor_y <= 62.0 || inside_island || self.dodging)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        time_sec: f32,
        lx: f32,
        ly: f32,
        center_x: f32,
        half_w: f32,
        inside_island: bool,
        expanded: bool,
        enabled: bool,
        window_under_top: bool,
        lbutton_down: bool,
        alt_down: bool,
    ) -> bool {
        self.trail.push_back((time_sec, lx, ly));
        while self.trail.len() > 2 && time_sec - self.trail.front().map(|p| p.0).unwrap_or(time_sec) > 0.12 {
            self.trail.pop_front();
        }

        if lbutton_down && !self.prev_lbutton_down && !inside_island {
            self.external_lbutton_drag = true;
        } else if !lbutton_down {
            self.external_lbutton_drag = false;
        }
        self.prev_lbutton_down = lbutton_down;

        if !enabled || expanded || !window_under_top {
            self.dodging = false;
            self.corridor_entered_at = None;
            self.corridor_last_at = None;
            self.top_edge_dwell_since = None;
            return false;
        }

        let speed_px_s = self.recent_speed(time_sec);
        let in_top_bar = (-4.0..=46.0).contains(&ly);
        let dx_center = (lx - center_x).abs();
        let half_span = half_w.max(52.0);
        let near_corridor =
            in_top_bar && !inside_island && dx_center > half_span && dx_center <= half_span + 180.0;

        if near_corridor {
            if self.corridor_entered_at.is_none() {
                self.corridor_entered_at = Some(time_sec);
            }
            self.corridor_last_at = Some(time_sec);
        } else if ly > 50.0 {
            self.corridor_entered_at = None;
            self.corridor_last_at = None;
        } else if !inside_island {
            self.corridor_entered_at = None;
        }

        if !self.dodging {
            let drag_in_top = self.external_lbutton_drag && ly <= 62.0;
            let fast_sweep = inside_island && speed_px_s >= 900.0;
            let in_grace = time_sec < self.summon_grace_until;
            let corridor_glide = !in_grace
                && ((near_corridor
                    && self.corridor_entered_at.is_some_and(|t0| time_sec - t0 >= 0.04)
                    && dx_center <= half_span + 56.0)
                    || (inside_island
                        && self.corridor_last_at.is_some_and(|tl| time_sec - tl <= 0.18)));
            let manual_alt = alt_down && ly <= 56.0;

            if drag_in_top || fast_sweep || corridor_glide || manual_alt {
                self.dodging = true;
                self.top_edge_dwell_since = None;
            }
        } else if ly > 56.0 && !self.external_lbutton_drag {
            self.dodging = false;
            self.top_edge_dwell_since = None;
        } else {
            let summoning = (-2.0..=2.0).contains(&ly)
                && dx_center <= 68.0
                && speed_px_s < 120.0
                && !lbutton_down;
            if summoning {
                let t0 = *self.top_edge_dwell_since.get_or_insert(time_sec);
                if time_sec - t0 >= 0.22 {
                    self.dodging = false;
                    self.corridor_entered_at = None;
                    self.corridor_last_at = None;
                    self.top_edge_dwell_since = None;
                    self.summon_grace_until = time_sec + 1.0;
                }
            } else {
                self.top_edge_dwell_since = None;
            }
        }

        self.dodging
    }

    fn recent_speed(&self, time_sec: f32) -> f32 {
        let Some(&last) = self.trail.back() else {
            return 0.0;
        };
        let mut first = last;
        for &pt in self.trail.iter().rev().skip(1) {
            first = pt;
            if time_sec - pt.0 >= 0.06 {
                break;
            }
        }
        let dt = last.0 - first.0;
        if dt <= 0.002 {
            0.0
        } else {
            ((last.1 - first.1).powi(2) + (last.2 - first.2).powi(2)).sqrt() / dt
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TabGuard;

    #[test]
    fn foreground_probe_only_runs_when_tab_dodge_can_use_it() {
        let mut guard = TabGuard::new();
        assert!(!guard.needs_top_bar(80.0, false, true));
        assert!(!guard.needs_top_bar(18.0, false, false));
        assert!(guard.needs_top_bar(62.0, false, true));
        assert!(guard.needs_top_bar(80.0, true, true));
        assert!(guard.step(0.0, 380.0, 20.0, 380.0, 93.0, true, false, true, true, false, true));
        assert!(guard.needs_top_bar(80.0, false, true));
        assert!(!guard.step(0.1, 380.0, 80.0, 380.0, 93.0, false, false, true, true, false, false));
        assert!(!guard.needs_top_bar(80.0, false, true));
    }

    #[test]
    fn direct_slow_vertical_approach_does_not_dodge() {
        let mut tg = TabGuard::new();
        let cx = 380.0;
        let hw = 93.0;
        // Slowly move straight up from webpage (y=120 -> 20) into island center
        assert!(!tg.step(0.00, cx, 120.0, cx, hw, false, false, true, true, false, false));
        assert!(!tg.step(0.10, cx, 80.0, cx, hw, false, false, true, true, false, false));
        assert!(!tg.step(0.20, cx, 42.0, cx, hw, true, false, true, true, false, false));
        assert!(!tg.step(0.25, cx, 18.0, cx, hw, true, false, true, true, false, false));
    }

    #[test]
    fn horizontal_corridor_glide_anticipates_and_stays_dodged_until_leaving_tabs() {
        let mut tg = TabGuard::new();
        let cx = 380.0;
        let hw = 93.0;
        // Enter browser tab strip corridor from the left at y=18 and slide toward island
        assert!(!tg.step(0.00, cx - 180.0, 18.0, cx, hw, false, false, true, true, false, false));
        // After >=40ms within half_w + 56px, anticipatory dodge engages BEFORE touching island
        assert!(tg.step(0.05, cx - 130.0, 18.0, cx, hw, false, false, true, true, false, false));
        // Pausing right over the tab's close button inside the island region must NOT pop back
        assert!(tg.step(0.60, cx - 20.0, 18.0, cx, hw, false, false, true, true, false, false));
        // Leaving below y=56 restores the island
        assert!(!tg.step(0.70, cx - 20.0, 72.0, cx, hw, false, false, true, true, false, false));
    }

    #[test]
    fn fast_sweep_into_island_dodges() {
        let mut tg = TabGuard::new();
        let cx = 380.0;
        let hw = 93.0;
        assert!(!tg.step(0.00, cx, 110.0, cx, hw, false, false, true, true, false, false));
        // 90px in 0.05s = 1800 px/s -> triggers fast_sweep
        assert!(tg.step(0.05, cx, 20.0, cx, hw, true, false, true, true, false, false));
    }

    #[test]
    fn confirmed_files_override_tab_dodge_until_drag_leave() {
        let mut guard = TabGuard::new();
        let mut drag = |t, x, y, files| {
            guard.step(t, x, y, 380.0, 93.0, x == 380.0, false,
                TabGuard::enabled_for_drag(true, files), true, true, false)
        };
        assert!(!drag(0.00, 180.0, 80.0, 0));
        assert!(drag(0.05, 380.0, 32.0, 0));
        assert!(!drag(0.06, 380.0, 32.0, 2));
        assert!(drag(0.10, 380.0, 32.0, 0));
    }

    #[test]
    fn external_drag_into_top_bar_dodges_and_desktop_never_dodges() {
        let mut tg = TabGuard::new();
        let cx = 380.0;
        let hw = 93.0;
        // Start LMB press outside island (dragging a browser tab or window titlebar)
        assert!(!tg.step(0.00, cx - 200.0, 80.0, cx, hw, false, false, true, true, true, false));
        assert!(tg.step(0.05, cx, 32.0, cx, hw, true, false, true, true, true, false));
        // Over empty desktop (window_under_top = false), never dodge
        assert!(!tg.step(0.10, cx, 32.0, cx, hw, true, false, true, false, true, false));
    }

    #[test]
    fn deliberate_top_edge_dwell_summons_island_back() {
        let mut tg = TabGuard::new();
        let cx = 380.0;
        let hw = 93.0;
        // Enter dodge via Alt + top strip
        assert!(tg.step(0.00, cx, 20.0, cx, hw, false, false, true, true, false, true));
        // Move to top bezel at t=0.10, rest still at t=0.15, and hold >= 0.22s
        assert!(tg.step(0.10, cx, 1.0, cx, hw, false, false, true, true, false, false));
        assert!(tg.step(0.15, cx, 1.0, cx, hw, false, false, true, true, false, false));
        assert!(!tg.step(0.40, cx, 1.0, cx, hw, false, false, true, true, false, false));
        // Remains unsuppressed while resting at top center during drop-in
        assert!(!tg.step(0.55, cx, 1.0, cx, hw, false, false, true, true, false, false));
    }

    #[test]
    fn resting_at_top_center_before_dropin_does_not_self_dodge() {
        let mut tg = TabGuard::new();
        let cx = 380.0;
        let hw = 51.0;
        assert!(!tg.step(0.00, cx, 1.0, cx, hw, false, false, true, true, false, false));
        assert!(!tg.step(0.20, cx, 1.0, cx, hw, false, false, true, true, false, false));
        assert!(!tg.step(0.60, cx, 1.0, cx, hw, false, false, true, true, false, false));
    }
}
