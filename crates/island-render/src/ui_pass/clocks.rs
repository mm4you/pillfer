use super::*;
use island_core::clocks::duration_text;

impl UiPass {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_clock_badges(
        &self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, alpha: f32,
        right: f32, top: f32, bottom: f32, zones: &mut Vec<HitZone>,
    ) -> f32 {
        if !snap.stopwatch_running { return right; }
        let cy = (top + bottom) * 0.5;
        let left = right - 82.;
        let zone = HitZone { id: HitZoneId::OpenClocks, left, top, right: right - 1., bottom };
        let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
        fill_round_rect(ctx, left + 2., cy - 9., right - 5., cy + 9., 8.,
            color(1., 1., 1., if hover { 0.19 } else { 0.08 } * alpha));
        draw_text(ctx, &format!("↑ {}", duration_text(snap.stopwatch_secs)), &self.font_small_center,
            D2D_RECT_F { left, top, right: right - 3., bottom },
            neutral(alpha));
        zones.push(zone);
        left
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_stopwatch(
        &self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, alpha: f32,
        left: f32, top: f32, right: f32, zones: &mut Vec<HitZone>,
    ) {
        let bottom = top + 24.0;
        let white = color(1., 1., 1., alpha);
        draw_text(ctx, snap.locale.t("stopwatch"), &self.font_small,
            D2D_RECT_F { left, top, right: right - 202., bottom }, white);
        draw_text(ctx, &duration_text(snap.stopwatch_secs), &self.font_small_right,
            D2D_RECT_F { left: right - 200., top, right: right - 136., bottom },
            neutral(alpha));
        for (id, label, left, right) in [
            (HitZoneId::WatchToggle, snap.locale.t(if snap.stopwatch_running { "pause" } else { "start" }), right - 124., right - 66.),
            (HitZoneId::WatchReset, snap.locale.t("reset"), right - 60., right),
        ] {
            let zone = HitZone { id, left, top, right, bottom };
            let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            fill_round_rect(ctx, left, top, right, bottom, 8.,
                color(1., 1., 1., if hover { 0.23 } else { 0.11 } * alpha));
            let icon = if id == HitZoneId::WatchReset { Glyph::RotateCcw }
                else if snap.stopwatch_running { Glyph::Pause } else { Glyph::Play };
            self.action(ctx,snap,zone,icon,label,alpha);
            zones.push(zone);
        }
    }
}
