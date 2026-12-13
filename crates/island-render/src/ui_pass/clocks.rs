use super::*;
use island_core::clocks::{duration_text, world_time};

impl UiPass {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_clock_badges(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        mut right: f32,
        top: f32,
        bottom: f32,
        zones: &mut Vec<HitZone>,
    ) -> f32 {
        let cy = (top + bottom) * 0.5;
        for (running, seconds, arrow, fg) in [
            (
                snap.clocks.stopwatch.running(),
                snap.reading.elapsed,
                "↑",
                color(0.45, 0.9, 1., alpha),
            ),
            (
                snap.clocks.timer_running(),
                snap.reading.remaining.unwrap_or_default(),
                "↓",
                color(1., 0.81, 0.42, alpha),
            ),
        ] {
            if !running {
                continue;
            }
            let left = right - 82.;
            let zone = HitZone {
                id: HitZoneId::OpenClocks,
                left,
                top,
                right: right - 1.,
                bottom,
            };
            let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            fill_round_rect(
                ctx,
                left + 2.,
                cy - 9.,
                right - 5.,
                cy + 9.,
                8.,
                color(1., 1., 1., if hover { 0.19 } else { 0.08 } * alpha),
            );
            draw_text(
                ctx,
                &format!("{arrow} {}", duration_text(seconds)),
                &self.font_small_center,
                D2D_RECT_F {
                    left,
                    top,
                    right: right - 3.,
                    bottom,
                },
                fg,
            );
            zones.push(zone);
            right = left;
        }
        right
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_clocks(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let t = |key: &'static str| snap.locale.t(key);
        let white = color(1., 1., 1., alpha);
        let mut button = |id, label: &str, x: f32, y: f32, end: f32| {
            let zone = HitZone {
                id,
                left: x,
                top: y,
                right: end,
                bottom: y + 24.,
            };
            let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            fill_round_rect(
                ctx,
                x,
                y,
                end,
                y + 24.,
                8.,
                color(1., 1., 1., if hover { 0.23 } else { 0.11 } * alpha),
            );
            draw_text(
                ctx,
                label,
                &self.font_small_center,
                D2D_RECT_F {
                    left: x,
                    top: y,
                    right: end,
                    bottom: y + 24.,
                },
                white,
            );
            zones.push(zone);
        };
        for stopwatch in [false, true] {
            let y = top + if stopwatch { 30. } else { 0. };
            let fg = if stopwatch {
                color(0.45, 0.9, 1., alpha)
            } else {
                color(1., 0.81, 0.42, alpha)
            };
            let title = if stopwatch {
                t("stopwatch")
            } else if snap.clocks.finished {
                t("timer_done")
            } else if let Some(timer) = snap.clocks.timer().filter(|s| !s.label.is_empty()) {
                &timer.label
            } else {
                t("timer")
            };
            let empty = !stopwatch && snap.clocks.timer().is_none();
            if empty {
                draw_text(
                    ctx,
                    t("timer_hint"),
                    &self.font_small,
                    D2D_RECT_F {
                        left,
                        top: y,
                        right: right - 130.,
                        bottom: y + 24.,
                    },
                    fg,
                );
                button(
                    HitZoneId::TimerToggle,
                    t("timer_new"),
                    right - 124.,
                    y,
                    right,
                );
                continue;
            }
            let seconds = if stopwatch {
                snap.reading.elapsed
            } else {
                snap.reading.remaining.unwrap_or_default()
            };
            draw_text(
                ctx,
                title,
                &self.font_small,
                D2D_RECT_F {
                    left,
                    top: y,
                    right: right - 202.,
                    bottom: y + 24.,
                },
                white,
            );
            draw_text(
                ctx,
                &duration_text(seconds),
                &self.font_small_right,
                D2D_RECT_F {
                    left: right - 200.,
                    top: y,
                    right: right - 136.,
                    bottom: y + 24.,
                },
                fg,
            );
            let (toggle, reset, running) = if stopwatch {
                (
                    HitZoneId::WatchToggle,
                    HitZoneId::WatchReset,
                    snap.clocks.stopwatch.running(),
                )
            } else {
                (
                    HitZoneId::TimerToggle,
                    HitZoneId::TimerClear,
                    snap.clocks.timer_running(),
                )
            };
            button(
                toggle,
                t(if running { "pause" } else { "start" }),
                right - 124.,
                y,
                right - 66.,
            );
            button(
                reset,
                t(if stopwatch { "reset" } else { "timer_clear" }),
                right - 60.,
                y,
                right,
            );
        }
        let width = (right - left) / 3.;
        for (i, (name, offset)) in [("UTC", 0), ("Mumbai", 330), ("Tokyo", 540)]
            .into_iter()
            .enumerate()
        {
            let x = left + i as f32 * width;
            let label = format!("{name}  {}", world_time(snap.reading.utc_minute, offset));
            draw_text(
                ctx,
                &label,
                &self.font_small_center,
                D2D_RECT_F {
                    left: x,
                    top: top + 59.,
                    right: x + width,
                    bottom: top + 81.,
                },
                color(0.82, 0.91, 1., alpha * 0.88),
            );
        }
    }
}
