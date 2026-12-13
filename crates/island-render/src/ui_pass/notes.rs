use super::*;

impl UiPass {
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
        let ink = color(0.98, 0.99, 1., alpha);
        let soft = color(0.84, 0.91, 1., 0.75 * alpha);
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
                    color(0.26, 0.65, 1., if hover { 0.52 } else { 0.34 } * alpha)
                } else {
                    color(1., 1., 1., if hover { 0.23 } else { 0.09 } * alpha)
                };
                fill_round_rect(ctx, x, y, x + w, y + 24., 8., bg);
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
        let rect = D2D_RECT_F {
            left: x + 6.,
            top,
            right: end - 6.,
            bottom: top + 24.,
        };
        if notes.draft.is_empty() {
            draw_text(ctx, t("note_hint"), &self.font_small, rect, soft);
        } else {
            // Keep the insertion point visible even for long lines or wide glyphs.
            let text = notes.editor_text();
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if let Some(layout) =
                ctx.layout(&notes.draft[..notes.cursor()], &self.font_small, 8000., 24.)
            {
                unsafe {
                    let _ = layout.GetMetrics(&mut metrics);
                }
            }
            let offset =
                (metrics.widthIncludingTrailingWhitespace + 8. - (rect.right - rect.left)).max(0.);
            unsafe {
                ctx.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            draw_text(
                ctx,
                &text,
                &self.font_small,
                D2D_RECT_F {
                    left: rect.left - offset,
                    right: rect.left - offset + 8000.,
                    ..rect
                },
                ink,
            );
            unsafe {
                ctx.PopAxisAlignedClip();
            }
        }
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
            let r = right - 133.;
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
                    color(0.55, 0.78, 1., 0.16 * alpha),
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
                right - 129.,
                y,
                53.,
                note.pinned,
            );
            button(
                zones,
                HitZoneId::NoteCopy(i),
                t("copy"),
                right - 72.,
                y,
                42.,
                false,
            );
            button(
                zones,
                HitZoneId::NoteDelete(i),
                "×",
                right - 26.,
                y,
                26.,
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
