use super::*;
use island_core::quick::Tool;

impl UiPass {
    pub(super) fn draw_quick(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        bounds: D2D_RECT_F,
        zones: &mut Vec<HitZone>,
    ) {
        let tools = &snap.config.quick_tools;
        let width: f32 = tools.iter().map(|tool| tool.width()).sum();
        let a = alpha
            * smoothstep(60., 91., bounds.bottom - bounds.top)
            * smoothstep(width - 35., width + 10., bounds.right - bounds.left);
        if a <= 0.01 {
            return;
        }
        let mut x = (bounds.left + bounds.right - width) * 0.5;
        let top = bounds.top + island_core::quick::HEADER_HEIGHT + 1.;
        let bottom = bounds.bottom - 9.;
        let white = |o| color(1., 1., 1., o * a);
        for &tool in tools {
            let left = x + 2.;
            x += tool.width();
            let right = x - 2.;
            let zone = HitZone {
                id: HitZoneId::Quick(tool),
                left,
                top,
                right,
                bottom,
            };
            let over = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            let bg = if over {
                neutral(0.21 * a)
            } else {
                white(0.065)
            };
            if over || tool == Tool::Hardware {
                fill_round_rect(ctx, left, top, right, bottom, 12., bg);
            }
            if tool == Tool::Hardware {
                let stats = snap.quick_stats;
                let ram = stats.and_then(|s| s.memory).and_then(|(used, total)| {
                    (total > 0).then(|| 100. * used as f64 / total as f64)
                });
                let rows = [
                    (snap.locale.t("cpu_label"), stats.and_then(|s| s.cpu), color(0.44, 0.81, 1., a)),
                    (snap.locale.t("gpu_label"), stats.and_then(|s| s.gpu), color(0.70, 0.64, 1., a)),
                    (snap.locale.t("ram_label"), ram, color(0.38, 0.91, 0.73, a)),
                ];
                for (i, (name, percent, ink)) in rows.into_iter().enumerate() {
                    let y = (top + bottom) * 0.5 + (i as f32 - 1.) * 15.;
                    let value = percent
                        .filter(|v| v.is_finite())
                        .map(|v| v.clamp(0., 100.).round() as u32);
                    let label = value.map_or("—", |n| snap.locale.percent(n as u8));
                    let rect = D2D_RECT_F {
                        left: left + 9.,
                        top: y - 7.5,
                        right: right - 9.,
                        bottom: y + 7.5,
                    };
                    draw_text(ctx, name, &self.font_small, rect, white(0.85));
                    draw_text(ctx, label, &self.font_small_right, rect, white(1.));
                    let start = left + 39.;
                    let end = right - 44.;
                    fill_round_rect(ctx, start, y - 2., end, y + 2., 2., white(0.13));
                    if let Some(n) = value.filter(|v| *v > 0) {
                        let w = ((end - start) * n as f32 / 100.).max(2.);
                        fill_round_rect(
                            ctx,
                            start,
                            y - 2.,
                            start + w,
                            y + 2.,
                            2f32.min(w * 0.5),
                            ink,
                        );
                    }
                }
            } else {
                let (cache, svg): (_, &[u8]) = match tool {
                    Tool::Audio => (
                        &self.quick_audio,
                        include_bytes!("../../assets/tool-icons/audio.svg"),
                    ),
                    Tool::Camera => (
                        &self.tool_icons[4],
                        include_bytes!("../../assets/tool-icons/camera.svg"),
                    ),
                    Tool::Clipboard => (
                        &self.tool_icons[1],
                        include_bytes!("../../assets/tool-icons/clipboard.svg"),
                    ),
                    Tool::Focus => (
                        &self.tool_icons[3],
                        include_bytes!("../../assets/tool-icons/timer.svg"),
                    ),
                    Tool::Settings => (
                        &self.system_icon,
                        include_bytes!("../../assets/tool-icons/settings.svg"),
                    ),
                    Tool::Hardware => unreachable!(),
                };
                let centre = (left + right) * 0.5;
                let icon = cache
                    .get_or_init(|| TabIcon::new(ctx, svg))
                    .as_ref()
                    .is_some_and(|icon| icon.draw(centre - ICON_SIZE * 0.5, top + 8., a));
                draw_text(
                    ctx,
                    snap.locale.t(tool.key()),
                    &self.font_small_center,
                    D2D_RECT_F {
                        left,
                        top: if icon { top + 25. } else { top },
                        right,
                        bottom: bottom - 3.,
                    },
                    white(if over { 1. } else { 0.89 }),
                );
            }
            if a > 0.85 {
                zones.push(zone);
            }
        }
    }

    pub(super) fn draw_quick_editor(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let pins = &snap.config.quick_tools;
        let white = |o| color(1., 1., 1., o * alpha);
        let mut buttons = Vec::new();
        let mut button = |id, label: &str, x: f32, y: f32, w: f32, selected: bool| {
            let zone = HitZone {
                id,
                left: x,
                top: y,
                right: x + w,
                bottom: y + 24.,
            };
            let over = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            preferences::surface(ctx, zone, alpha, selected, over);
            self.action(ctx, snap, zone, if selected { Glyph::Check } else { Glyph::Pin }, label, alpha);
            buttons.push(zone);
        };
        let back = HitZone {
            id: HitZoneId::Settings(SettingsPage::Home),
            left, top, right: left + 85., bottom: top + 25.,
        };
        if back.contains(snap.cursor_xy[0], snap.cursor_xy[1]) {
            preferences::surface(ctx, back, alpha, false, true);
        }
        draw_text(ctx, &format!("‹  {}", snap.locale.t("settings_back")), &self.font_small,
            D2D_RECT_F { left: left + 5., top, right: back.right, bottom: back.bottom },
            neutral(alpha));
        zones.push(back);
        draw_text(ctx, snap.locale.t("quick_edit"), &self.font_tab,
            D2D_RECT_F { left: back.right, top, right: right - 85., bottom: back.bottom },
            white(1.));
        if let Some(HitZoneId::QuickPin(tool)) = snap.keyboard_focus && pins.contains(&tool) {
            draw_text(ctx, snap.locale.t("quick_reorder_keys"), &self.font_small_right,
                D2D_RECT_F { left: right - 85., top, right, bottom: back.bottom },
                white(0.72));
        }
        let order = pins
            .iter()
            .copied()
            .chain(Tool::ALL.into_iter().filter(|t| !pins.contains(t)));
        for (i, tool) in order.enumerate() {
            let y = top + 34. + i as f32 * 33.;
            let pinned = i < pins.len();
            if pinned {
                let z = HitZone {
                    id: HitZoneId::QuickDrag(tool),
                    left,
                    top: y - 3.,
                    right: right - 95.,
                    bottom: y + 27.,
                };
                let hovered = z.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                if hovered || snap.active_drag_id == Some(z.id) {
                    fill_round_rect(ctx, z.left, z.top, z.right, z.bottom, 9., white(0.09));
                }
                if hovered
                    && let Some(HitZoneId::QuickDrag(from)) = snap.active_drag_id
                    && from != tool
                {
                    let edge = if pins
                        .iter()
                        .position(|t| *t == from)
                        .is_some_and(|pos| pos < i)
                    {
                        z.bottom
                    } else {
                        z.top
                    };
                    fill_round_rect(
                        ctx,
                        left,
                        edge - 1.,
                        right - 95.,
                        edge + 1.,
                        1.,
                        neutral(alpha),
                    );
                }
                for dx in [8., 12.] {
                    for dy in [8., 12., 16.] {
                        fill_circle(ctx, left + dx, y + dy, 1.1, white(0.55));
                    }
                }
                zones.push(z);
            }
            draw_text(
                ctx,
                snap.locale.t(tool.key()),
                &self.font_compact_title,
                D2D_RECT_F {
                    left: left + 26.,
                    top: y,
                    right: right - 96.,
                    bottom: y + 24.,
                },
                white(if pinned { 1. } else { 0.65 }),
            );
            button(
                HitZoneId::QuickPin(tool),
                snap.locale
                    .t(if pinned { "note_unpin" } else { "quick_pin" }),
                right - 88.,
                y,
                88.,
                pinned,
            );
        }
        zones.extend(buttons);
    }
}
