use super::*;
use island_core::booth::{Filter, Frame, Phase, STRIP_HEIGHT, SWATCH_H, SWATCH_W};
use std::sync::{Arc, Weak};

pub(crate) struct Preview {
    frame: Weak<Frame>,
    bitmap: ID2D1Bitmap,
    strip: ID2D1Bitmap,
}

impl UiPass {
    fn camera_bitmap(&self, ctx: &DrawContext<'_>, frame: &Arc<Frame>) -> Option<ID2D1Bitmap> {
        let mut cache = self.camera.borrow_mut();
        if let Some(old) = cache.as_mut() {
            if old.frame.as_ptr() == Arc::as_ptr(frame) {
                return Some(old.bitmap.clone());
            }
            let size = unsafe { old.bitmap.GetPixelSize() };
            if size.width == frame.width
                && size.height == frame.height
                && frame.width.checked_mul(frame.height)?.checked_mul(4)? as usize
                    == frame.rgba.len()
                && frame.swatches.len() == (SWATCH_W * STRIP_HEIGHT * 4) as usize
                && unsafe {
                    old.strip
                        .CopyFromMemory(None, frame.swatches.as_ptr().cast(), SWATCH_W * 4)
                }
                .is_ok()
                && unsafe {
                    old.bitmap
                        .CopyFromMemory(None, frame.rgba.as_ptr().cast(), frame.width * 4)
                }
                .is_ok()
            {
                old.frame = Arc::downgrade(frame);
                return Some(old.bitmap.clone());
            }
        }
        let bitmap = Self::bitmap(ctx, &frame.rgba, frame.width, frame.height)?;
        *cache = Some(Preview {
            frame: Arc::downgrade(frame),
            bitmap: bitmap.clone(),
            strip: Self::bitmap(ctx, &frame.swatches, SWATCH_W, STRIP_HEIGHT)?,
        });
        Some(bitmap)
    }

    pub(super) fn draw_camera(
        &self,
        factory: &ID2D1Factory1,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        bounds: D2D_RECT_F,
        zones: &mut Vec<HitZone>,
    ) {
        let D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        } = bounds;
        let view = snap.booth;
        let body = bottom - top - 31.;
        if body < 80. || right - left < 250. {
            return;
        }
        let live = view.phase == Phase::Live;
        let edge = if live { right - 88. } else { right };
        let white = |a| color(1., 1., 1., a * alpha);
        let mut button = |id, label: &str, area: D2D_RECT_F, active: bool, enabled: bool| {
            let D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            } = area;
            let zone = HitZone {
                id,
                left,
                top,
                right,
                bottom,
            };
            let hover = enabled && zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            if let HitZoneId::CameraFilter(index) = id {
                let bg = if active {
                    0.16
                } else if hover {
                    0.13
                } else {
                    0.05
                };
                fill_round_rect(ctx, left, top, right, bottom, 7., white(bg));
                if active || hover {
                    draw_stroke_round_rect(
                        ctx,
                        left + 0.5,
                        top + 0.5,
                        right - 0.5,
                        bottom - 0.5,
                        6.5,
                        1.,
                        white(if active { 0.88 } else { 0.28 }),
                    );
                }
                if let Some(preview) = self.camera.borrow().as_ref() {
                    let cy = (top + bottom) * 0.5;
                    let h = (bottom - top - 5.).clamp(1., 17.);
                    let src = D2D_RECT_F {
                        left: 0.,
                        top: index as f32 * SWATCH_H as f32,
                        right: SWATCH_W as f32,
                        bottom: (index + 1) as f32 * SWATCH_H as f32,
                    };
                    let dst = D2D_RECT_F {
                        left: left + 4.,
                        top: cy - h / 2.,
                        right: left + 4. + h * 1.5,
                        bottom: cy + h / 2.,
                    };
                    unsafe {
                        ctx.DrawBitmap(
                            &preview.strip,
                            Some(&dst),
                            alpha,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            Some(&src),
                            None,
                        );
                    }
                }
                draw_text(
                    ctx,
                    snap.locale.t(label),
                    &self.font_small_center,
                    D2D_RECT_F {
                        left: left + 30.,
                        top,
                        right: right - 1.,
                        bottom,
                    },
                    white(if active || hover { 1.0 } else { 0.78 }),
                );
                if enabled {
                    zones.push(zone);
                }
                return;
            }
            let intensity = if active {
                0.94
            } else if hover {
                0.22
            } else {
                0.09
            };
            fill_round_rect(ctx, left, top, right, bottom, 8., white(intensity));
            draw_text(
                ctx,
                snap.locale.t(label),
                &self.font_small_center,
                area,
                if active {
                    color(0.05, 0.05, 0.06, alpha)
                } else {
                    white(if enabled { 0.94 } else { 0.4 })
                },
            );
            if enabled {
                zones.push(zone);
            }
        };
        let action = |left, right| D2D_RECT_F {
            left,
            top: bottom - 25.,
            right,
            bottom,
        };
        let returning = view.frame.is_none() && matches!(view.phase, Phase::Saved | Phase::Saving | Phase::SaveFailed);
        if returning {
            let mid = top + body * 0.5;
            let key = match view.phase {
                Phase::Saved if view.open_failed => "photo_open_failed",
                Phase::Saved => "photo_saved",
                Phase::Saving => "photo_saving",
                _ => "photo_failed",
            };
            draw_text(ctx, snap.locale.t(key), &self.font_small_center,
                D2D_RECT_F { left, top: mid - 25., right, bottom: mid }, white(0.94));
            if view.phase == Phase::Saved
                && let Some(name) = view.saved.as_deref().and_then(|p| p.file_name())
            {
                draw_text(ctx, &name.to_string_lossy(), &self.font_small_center,
                    D2D_RECT_F { left, top: mid, right, bottom: mid + 25. }, white(0.68));
            }
        } else if let Some(frame) = view.frame.as_ref() {
            let Some(bitmap) = self.camera_bitmap(ctx, frame) else {
                return;
            };
            let scale = ((edge - left) / frame.width as f32).min(body / frame.height as f32);
            let w = frame.width as f32 * scale;
            let h = frame.height as f32 * scale;
            draw_rounded_bitmap(
                factory,
                ctx,
                &bitmap,
                (left + edge - w) * 0.5,
                top + (body - h) * 0.5,
                w,
                h,
                10.,
                alpha,
                0.15,
            );
            if live {
                let step = (body + 3.) / 6.;
                for (index, f) in Filter::ALL.iter().enumerate() {
                    let y = top + step * index as f32;
                    button(
                        HitZoneId::CameraFilter(index as u8),
                        f.key(),
                        D2D_RECT_F {
                            left: edge + 7.,
                            top: y,
                            right,
                            bottom: y + step - 3.,
                        },
                        view.filter == *f,
                        live,
                    );
                }
            }
        }
        if returning && view.phase == Phase::SaveFailed {
            let mid = (left + right) * 0.5;
            button(HitZoneId::CameraStart, "photo_retake", action(mid - 64., mid + 64.), true, true);
        } else if view.frame.is_some() || returning {
            let mid = (left + right) * 0.5;
            if live {
                button(
                    HitZoneId::CameraShutter,
                    "photo_shoot",
                    action(mid - 64., mid + 64.),
                    view.can_shoot(),
                    view.can_shoot(),
                );
            } else {
                button(
                    HitZoneId::CameraStart,
                    "photo_retake",
                    action(left, left + 96.),
                    false,
                    view.phase != Phase::Saving,
                );
                let area = action(left + 103., right);
                match view.phase {
                    Phase::Saved => {
                        let copy = match snap.copy_feedback {
                            Some(true) => "copied",
                            Some(false) => "copy_error",
                            None => "photo_copy",
                        };
                        button(HitZoneId::CameraCopy, copy, action(area.left, right - 111.), false, true);
                        button(HitZoneId::CameraOpen, if view.open_failed && !returning { "photo_open_failed" } else { "photo_open" }, action(right - 104., right), true, true);
                    }
                    Phase::Saving => {
                        let key = "photo_saving";
                        draw_text(
                            ctx,
                            snap.locale.t(key),
                            &self.font_small_center,
                            area,
                            white(0.86),
                        );
                    }
                    _ => {
                        let copy = match snap.copy_feedback {
                            Some(true) => "copied",
                            Some(false) => "copy_error",
                            None => "photo_copy_image",
                        };
                        button(HitZoneId::CameraCopyImage, copy, action(area.left, right - 107.), false, true);
                        button(
                            HitZoneId::CameraSave,
                            if view.phase == Phase::SaveFailed { "photo_retry_save" } else { "photo_save" },
                            action(right - 100., right),
                            true,
                            true,
                        );
                    }
                }
            }
        } else {
            let starting = view.phase == Phase::Starting;
            let key = match view.phase {
                Phase::Starting => "photo_starting",
                Phase::Unavailable => "photo_unavailable",
                Phase::AccessDenied => "photo_denied",
                _ => "camera",
            };
            draw_text(
                ctx,
                snap.locale.t(key),
                &self.font_small_center,
                D2D_RECT_F {
                    left,
                    top,
                    right,
                    bottom: bottom - 31.,
                },
                white(0.84),
            );
            if !starting {
                let mid = (left + right) * 0.5;
                let denied = view.phase == Phase::AccessDenied;
                button(
                    HitZoneId::CameraPermissions,
                    "photo_permissions",
                    action(left, mid - 3.),
                    denied,
                    true,
                );
                button(
                    HitZoneId::CameraStart,
                    if view.phase == Phase::Off {
                        "photo_start"
                    } else {
                        "photo_retry"
                    },
                    action(mid + 3., right),
                    !denied,
                    true,
                );
            }
        }
    }
}
