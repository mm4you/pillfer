use super::*;

use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;

impl UiPass {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_editor(&self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, alpha: f32,
        x: f32, top: f32, end: f32, zones: &mut Vec<HitZone>) {
        let notes = snap.notes;
        let palette = snap.tools_sub == ToolsSubTab::Palette;
        let ink = neutral(alpha);
        let soft = neutral(0.75 * alpha);
        fill_round_rect(
            ctx,
            x,
            top,
            end,
            top + 24.,
            8.,
            color(0., 0., 0., 0.24 * alpha),
        );
        zones.push(HitZone {
            id: HitZoneId::NoteInput,
            left: x,
            top,
            right: end,
            bottom: top + 24.,
        });
        let mut rect = D2D_RECT_F {
            left: x + 6.,
            top,
            right: end - 6.,
            bottom: top + 24.,
        };
        let (line, caret) = snap.note_preview.unwrap_or_else(|| {
            if palette { return (&snap.palette.query, snap.note_selection.1); }
            (
                notes.draft.as_str(),
                notes.draft[..notes.cursor()].encode_utf16().count() as u32,
            )
        });
        if line.is_empty() {
            if snap.note_focused {
                fill_round_rect(ctx, rect.left, top + 5., rect.left + 1., top + 19., 0., ink);
                rect.left += 4.;
            }
            draw_text(ctx, snap.locale.t(if palette { "search" } else { "note_hint" }), &self.font_small, rect, soft);
        } else if let Some(layout) = ctx.layout(line, &self.font_small, 16000., 24.) {
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            let (mut cx, mut cy) = (0., 0.);
            let mut metrics = DWRITE_TEXT_METRICS::default();
            unsafe {
                let _ = layout.HitTestTextPosition(caret, false, &mut cx, &mut cy, &mut hit);
                let _ = layout.GetMetrics(&mut metrics);
            }
            let width = (rect.right - rect.left - 2.).max(1.);
            let offset = self.note_scroll.get().clamp(cx - width, cx).clamp(
                0.,
                (metrics.widthIncludingTrailingWhitespace - width).max(0.),
            );
            self.note_scroll.set(offset);
            let origin = rect.left - offset;
            unsafe {
                ctx.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            let (start, end) = snap.note_selection;
            if snap.note_focused && snap.note_preview.is_none() && start < end {
                let mut spans = [DWRITE_HIT_TEST_METRICS::default(); 16];
                let mut count = 0;
                unsafe {
                    let _ = layout.HitTestTextRange(
                        start,
                        end - start,
                        origin,
                        top,
                        Some(&mut spans),
                        &mut count,
                    );
                }
                for span in spans.iter().take(count as usize) {
                    fill_round_rect(
                        ctx,
                        span.left,
                        top + 3.,
                        span.left + span.width,
                        top + 21.,
                        0.,
                        neutral(0.42 * alpha),
                    );
                }
            }
            unsafe {
                ctx.DrawTextLayout(
                    Vector2 { X: origin, Y: top },
                    &layout,
                    brush(ctx, ink),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
            if snap.note_focused {
                fill_round_rect(
                    ctx,
                    origin + cx,
                    top + 5.,
                    origin + cx + 1.,
                    top + 19.,
                    0.,
                    ink,
                );
            }
            unsafe {
                ctx.PopAxisAlignedClip();
            }
            let mut matrix = Matrix3x2::identity();
            unsafe { ctx.GetTransform(&mut matrix); }
            self.note_line.replace(Some((layout, origin * matrix.M11 + matrix.M31, matrix.M11)));
        }
    }

    pub(crate) fn commit_note_line(&mut self) {
        self.presented_line = self.note_line.get_mut().take();
    }

    // DirectWrite and the Windows edit both address positions in UTF-16 units.
    pub(crate) fn note_position(&self, x: f32) -> u32 {
        let Some((layout, origin, scale)) = self.presented_line.as_ref() else {
            return 0;
        };
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        let mut trailing = windows_core::BOOL::default();
        let mut inside = windows_core::BOOL::default();
        unsafe {
            if layout
                .HitTestPoint((x - origin) / scale, 12., &mut trailing, &mut inside, &mut hit)
                .is_err()
            {
                return 0;
            }
        }
        hit.textPosition + if trailing.as_bool() { hit.length } else { 0 }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_notes(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let notes = snap.notes;
        let t = |key: &'static str| snap.locale.t(key);
        let ink = neutral(alpha);
        let soft = neutral(0.75 * alpha);
        let button =
            |zones: &mut Vec<HitZone>, id, label: &str, x: f32, y: f32, w: f32, active: bool| {
                let zone = HitZone {
                    id,
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + 24.,
                };
                let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                let bg = if active {
                    neutral(if hover { 0.32 } else { 0.18 } * alpha)
                } else {
                    color(1., 1., 1., if hover { 0.23 } else { 0.09 } * alpha)
                };
                fill_round_rect(ctx, x, y, x + w, y + 24., 8., bg);
                let icon = match id {
                    HitZoneId::NoteSave => Some(if notes.editing.is_some(){Glyph::Check}else{Glyph::Plus}),
                    HitZoneId::NotePin(_) => Some(if active {Glyph::Check}else{Glyph::Pin}),
                    HitZoneId::NoteCopy(_) => Some(Glyph::Copy),
                    HitZoneId::NoteDelete(_) => Some(Glyph::Trash2),
                    _ => None,
                };
                if let Some(icon) = icon {
                    self.action(ctx,snap,zone,icon,label,alpha);
                    zones.push(zone);
                    return;
                }
                draw_text(
                    ctx,
                    label,
                    &self.font_small_center,
                    D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + 24.,
                    },
                    ink,
                );
                zones.push(zone);
            };
        button(
            zones,
            HitZoneId::NoteType,
            t(if notes.todo { "note_task" } else { "notes" }),
            left,
            top,
            64.,
            notes.todo,
        );
        button(
            zones,
            HitZoneId::NoteSave,
            t(if notes.editing.is_some() {
                "note_save"
            } else {
                "note_add"
            }),
            right - 48.,
            top,
            48.,
            !notes.draft.trim().is_empty(),
        );
        let x = left + 69.;
        let end = right - 53.;
        self.draw_editor(ctx, snap, alpha, x, top, end, zones);
        if notes.rows.is_empty() {
            draw_text(
                ctx,
                t("note_empty"),
                &self.font_small_center,
                D2D_RECT_F {
                    left,
                    top: top + 42.,
                    right,
                    bottom: top + 76.,
                },
                soft,
            );
        }
        for (i, note) in notes
            .rows
            .iter()
            .enumerate()
            .skip(notes.page.offset())
            .take(ToolPage::ROWS)
        {
            let y = top + 30. + (i - notes.page.offset()) as f32 * 28.;
            if let Some(done) = note.done {
                button(
                    zones,
                    HitZoneId::NoteCheck(i),
                    if done { "✓" } else { "□" },
                    left,
                    y,
                    25.,
                    done,
                );
            }
            let l = if note.done.is_some() {
                left + 29.
            } else {
                left
            };
            let r = right - 147.;
            let row = HitZone {
                id: HitZoneId::NoteEdit(i),
                left: l,
                top: y,
                right: r,
                bottom: y + 24.,
            };
            let hover = row.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            if hover || notes.editing == Some(i) {
                fill_round_rect(
                    ctx,
                    l,
                    y,
                    r,
                    y + 24.,
                    7.,
                    neutral(0.16 * alpha),
                );
            }
            let bounds = D2D_RECT_F {
                left: l + 4.,
                top: y,
                right: r - 4.,
                bottom: y + 24.,
            };
            let fg = if note.done == Some(true) { soft } else { ink };
            if hover {
                draw_marquee_text(
                    ctx,
                    &note.text,
                    &self.font_small,
                    bounds,
                    snap.time_sec,
                    fg,
                    false,
                );
            } else {
                draw_text(ctx, &note.text, &self.font_small, bounds, fg);
            }
            zones.push(row);
            button(
                zones,
                HitZoneId::NotePin(i),
                t(if note.pinned {
                    "note_unpin"
                } else {
                    "note_pin"
                }),
                right - 143.,
                y,
                53.,
                note.pinned,
            );
            button(
                zones,
                HitZoneId::NoteCopy(i),
                t("copy"),
                right - 86.,
                y,
                42.,
                false,
            );
            button(
                zones,
                HitZoneId::NoteDelete(i),
                t("note_delete"),
                right - 40.,
                y,
                40.,
                false,
            );
        }
        if notes.can_undo() {
            button(
                zones,
                HitZoneId::NoteUndo,
                t("note_undo"),
                right - 80.,
                bottom - 24.,
                80.,
                false,
            );
        }
        if notes.save_error || notes.at_limit() {
            draw_text(
                ctx,
                t(if notes.save_error {
                    "note_fail"
                } else {
                    "note_limit"
                }),
                &self.font_small,
                D2D_RECT_F {
                    left,
                    top: bottom - 21.,
                    right: left + 104.,
                    bottom,
                },
                color(1., 0.68, 0.46, alpha),
            );
        }
    }
}
