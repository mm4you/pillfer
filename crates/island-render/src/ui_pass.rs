use anyhow::Result;
use island_core::{
    AgentState, AgentStatus, AudioState, BatteryState, Config, ExpandedTab, HitZone, HitZoneId,
    IslandMode, MaterialMode, MediaState, PillLayout, PrivacyState, ShapeMode,
};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, ID2D1Bitmap,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows_core::w;
use windows_numerics::{Matrix3x2, Vector2};

pub struct UiSnapshot<'a> {
    pub mode: IslandMode,
    pub tab: ExpandedTab,
    pub expand_t: f32,
    pub compact_t: f32,
    pub drop_opacity: f32,
    pub yield_fade: f32,
    pub time_sec: f32,
    pub cursor_xy: [f32; 2],
    pub layout: &'a PillLayout,
    pub config: &'a Config,
    pub media: &'a MediaState,
    pub audio: &'a AudioState,
    pub privacy: &'a PrivacyState,
    pub battery: &'a BatteryState,
    pub agents: &'a AgentState,
    pub live_capture_active: bool,
    pub volume_hud_alpha: f32,
}

pub struct UiPass {
    dwrite: IDWriteFactory,
    font_title: IDWriteTextFormat,
    font_compact_title: IDWriteTextFormat,
    font_sub: IDWriteTextFormat,
    font_small: IDWriteTextFormat,
    font_small_center: IDWriteTextFormat,
    font_small_right: IDWriteTextFormat,
    font_tab: IDWriteTextFormat,
    artwork_cache: Option<(u64, ID2D1Bitmap)>,
}

impl UiPass {
    pub fn new(dwrite: &IDWriteFactory) -> Result<Self> {
        let mk = |size: f32,
                  weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
                  align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
                  with_ellipsis: bool|
         -> Result<IDWriteTextFormat> {
            let fmt = unsafe {
                dwrite.CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?
            };
            unsafe {
                fmt.SetTextAlignment(align)?;
                fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                if with_ellipsis {
                    if let Ok(ellipsis) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
                        let trim = DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        };
                        let _ = fmt.SetTrimming(&trim, &ellipsis);
                    }
                }
            }
            Ok(fmt)
        };

        Ok(Self {
            dwrite: dwrite.clone(),
            font_title: mk(14.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_compact_title: mk(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            font_sub: mk(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_small: mk(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_small_center: mk(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
            font_small_right: mk(10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, true)?,
            font_tab: mk(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
            artwork_cache: None,
        })
    }

    fn ensure_artwork(&mut self, ctx: &ID2D1DeviceContext, media: &MediaState) -> Option<ID2D1Bitmap> {
        if media.artwork_rev == 0 {
            self.artwork_cache = None;
            return None;
        }
        if let Some((rev, bmp)) = &self.artwork_cache {
            if *rev == media.artwork_rev {
                return Some(bmp.clone());
            }
        }
        let rgba = media.artwork_rgba.as_ref()?;
        if media.artwork_w == 0 || media.artwork_h == 0 {
            return None;
        }
        let mut premul = vec![0u8; rgba.len()];
        for (dst, src) in premul.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
            let a = src[3] as f32 / 255.0;
            dst[0] = (src[0] as f32 * a) as u8;
            dst[1] = (src[1] as f32 * a) as u8;
            dst[2] = (src[2] as f32 * a) as u8;
            dst[3] = src[3];
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let bmp = unsafe {
            ctx.CreateBitmap(
                D2D_SIZE_U {
                    width: media.artwork_w,
                    height: media.artwork_h,
                },
                Some(premul.as_ptr() as *const c_void),
                media.artwork_w * 4,
                &props,
            )
        }
        .ok()?;
        let bmp_base: ID2D1Bitmap = bmp.into();
        self.artwork_cache = Some((media.artwork_rev, bmp_base.clone()));
        Some(bmp_base)
    }

    pub fn render(
        &mut self,
        factory: &ID2D1Factory1,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
    ) -> Vec<HitZone> {
        let mut zones = Vec::with_capacity(22);
        let l = snap.layout;
        let left = l.center_x - l.width * 0.5;
        let right = l.center_x + l.width * 0.5;
        let top = l.top_y;
        let bottom = l.top_y + l.height;
        let master_alpha = (snap.yield_fade * snap.drop_opacity).clamp(0.0, 1.0);
        if master_alpha <= 0.02 || bottom <= 2.0 {
            return zones;
        }

        zones.push(HitZone {
            id: HitZoneId::IslandBody,
            left,
            top,
            right,
            bottom,
        });

        let artwork_bmp = self.ensure_artwork(ctx, snap.media);

        unsafe {
            ctx.BeginDraw();
            ctx.SetTransform(&Matrix3x2::identity());
            let clip_rect = D2D_RECT_F {
                left: left + 3.0,
                top: (top + 1.0).max(0.0),
                right: right - 3.0,
                bottom: bottom - 2.0,
            };
            ctx.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        let expand_a = smoothstep(0.42, 0.96, snap.expand_t) * master_alpha;
        let compact_a = (1.0 - smoothstep(0.05, 0.50, snap.expand_t)) * master_alpha;

        if compact_a > 0.02 {
            self.draw_compact_or_idle(
                factory,
                ctx,
                snap,
                &artwork_bmp,
                compact_a,
                left,
                top,
                right,
                bottom,
            );
        }

        if expand_a > 0.02 {
            let bloom = 0.94 + 0.06 * smoothstep(0.42, 1.0, snap.expand_t);
            let cx = (left + right) * 0.5;
            let cy = (top + bottom) * 0.5;
            unsafe {
                ctx.SetTransform(&Matrix3x2::scale_around(bloom, bloom, Vector2 { X: cx, Y: cy }));
            }
            self.draw_expanded(
                factory,
                ctx,
                snap,
                &artwork_bmp,
                expand_a,
                left,
                top,
                right,
                bottom,
                &mut zones,
            );
            unsafe {
                ctx.SetTransform(&Matrix3x2::identity());
            }
        }

        unsafe {
            ctx.PopAxisAlignedClip();
        }

        if l.sub_radius > 9.0 && master_alpha > 0.05 {
            self.draw_metaball_orb(ctx, snap, master_alpha);
        }

        unsafe {
            let _ = ctx.EndDraw(None, None);
        }
        zones
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_or_idle(
        &self,
        factory: &ID2D1Factory1,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        artwork: &Option<ID2D1Bitmap>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    ) {
        let cy = (top + bottom) * 0.5;

        if snap.volume_hud_alpha > 0.05 {
            let a = alpha * snap.volume_hud_alpha;
            let bar_x = left + 40.0;
            let bar_w = (right - left - 78.0).max(24.0);
            draw_text(
                ctx,
                if snap.audio.master_muted { "MUTE" } else { "VOL" },
                &self.font_small,
                D2D_RECT_F {
                    left: left + 10.0,
                    top,
                    right: left + 40.0,
                    bottom,
                },
                color(0.95, 0.97, 1.0, a * 0.90),
            );
            fill_round_rect(
                ctx,
                bar_x,
                cy - 2.0,
                bar_x + bar_w,
                cy + 2.0,
                2.0,
                color(1.0, 1.0, 1.0, 0.18 * a),
            );
            let fill_v = if snap.audio.master_muted {
                0.0
            } else {
                snap.audio.master_volume.clamp(0.0, 1.0)
            };
            if fill_v > 0.01 {
                fill_round_rect(
                    ctx,
                    bar_x,
                    cy - 2.0,
                    bar_x + bar_w * fill_v,
                    cy + 2.0,
                    2.0,
                    color(0.96, 0.98, 1.0, 0.95 * a),
                );
            }
            let pct = format!("{}%", (snap.audio.master_volume * 100.0).round() as u32);
            draw_text(
                ctx,
                &pct,
                &self.font_small_right,
                D2D_RECT_F {
                    left: right - 36.0,
                    top,
                    right: right - 10.0,
                    bottom,
                },
                color(0.95, 0.97, 1.0, a * 0.90),
            );
            return;
        }

        let is_notch = snap.config.shape_mode == ShapeMode::MacBookNotch;
        let show_media = snap.media.active && snap.compact_t > 0.2;
        if show_media {
            // Apple Compact Pill / Notch: squircle artwork on left, scrolling title in center, 5 slim waveform bars on right
            let edge_pad = if is_notch { 9.0 } else { 5.0 };
            let art_size = 18.0;
            let ax = left + edge_pad;
            let ay = cy - art_size * 0.5;
            if let Some(bmp) = artwork {
                draw_rounded_bitmap(factory, ctx, bmp, ax, ay, art_size, art_size, 5.0, alpha, 0.14);
            } else {
                fill_round_rect(
                    ctx,
                    ax,
                    ay,
                    ax + art_size,
                    ay + art_size,
                    5.0,
                    luminous_wave_color(snap.media.accent_rgb, 0.85 * alpha),
                );
            }

            let bars = 5usize;
            let bar_w = 1.8;
            let gap = 1.8;
            let total_bw = bars as f32 * bar_w + (bars - 1) as f32 * gap;
            let bx0 = right - (edge_pad + 3.5) - total_bw;

            let title = if snap.media.title.is_empty() {
                "Playing"
            } else {
                snap.media.title.as_str()
            };
            draw_marquee_text(
                &self.dwrite,
                ctx,
                title,
                &self.font_compact_title,
                D2D_RECT_F {
                    left: ax + art_size + 7.0,
                    top: top + 1.0,
                    right: bx0 - 7.0,
                    bottom: bottom - 1.0,
                },
                snap.time_sec,
                color(0.97, 0.98, 1.0, 0.95 * alpha),
                true,
            );

            let bar_col = luminous_wave_color(snap.media.accent_rgb, 0.96 * alpha);
            for i in 0..bars {
                let spec = snap.audio.spectrum[(i * 4).min(23)];
                let pulse = if snap.media.playing {
                    0.22 + 0.78 * spec.max((snap.time_sec * 4.8 + i as f32 * 1.1).sin().abs() * 0.30)
                } else {
                    0.18
                };
                let bh = 3.0 + pulse * 10.5;
                let x = bx0 + i as f32 * (bar_w + gap);
                fill_round_rect(ctx, x, cy - bh * 0.5, x + bar_w, cy + bh * 0.5, 0.9, bar_col);
            }
        } else {
            // Pure minimal Idle: only show real sensors (Cam/Mic/AI/Battery) — no decorative filler dot
            let idle_pad = if is_notch { 12.0 } else { 10.0 };
            let mut cursor_x = left + idle_pad;
            if snap.privacy.cam_active {
                fill_circle(ctx, cursor_x + 3.0, cy, 3.0, color(0.18, 0.88, 0.42, alpha));
                cursor_x += 10.0;
            }
            if snap.privacy.mic_active {
                fill_circle(ctx, cursor_x + 3.0, cy, 3.0, color(1.0, 0.62, 0.14, alpha));
            }

            if snap.agents.pending_permission.is_some() || snap.agents.has_live_activity() {
                let lbl = if snap.agents.pending_permission.is_some() {
                    "AI ASK"
                } else {
                    "AI"
                };
                draw_text(
                    ctx,
                    lbl,
                    &self.font_small_right,
                    D2D_RECT_F {
                        left: right - idle_pad - 44.0,
                        top,
                        right: right - idle_pad,
                        bottom,
                    },
                    color(0.76, 0.92, 1.0, 0.92 * alpha),
                );
            } else if snap.battery.has_battery {
                let right_edge = right - idle_pad;
                draw_battery_glyph(
                    ctx,
                    right_edge - 46.0,
                    cy,
                    snap.battery.percent,
                    snap.battery.charging,
                    alpha,
                );
                let txt = format!("{}%", snap.battery.percent);
                draw_text(
                    ctx,
                    &txt,
                    &self.font_small_right,
                    D2D_RECT_F {
                        left: right_edge - 30.0,
                        top,
                        right: right_edge,
                        bottom,
                    },
                    color(0.95, 0.97, 1.0, 0.88 * alpha),
                );
            }
        }
    }

    fn draw_metaball_orb(&self, ctx: &ID2D1DeviceContext, snap: &UiSnapshot<'_>, alpha: f32) {
        let l = snap.layout;
        let pulse = (snap.time_sec * 3.5).sin() * 0.5 + 0.5;
        let col = if snap.agents.pending_permission.is_some() {
            color(1.0, 0.72, 0.22, alpha)
        } else {
            color(0.68, 0.90, 1.0, (0.75 + 0.25 * pulse) * alpha)
        };
        draw_circle_stroke(ctx, l.sub_center_x, l.sub_center_y, l.sub_radius * 0.42, 2.0, col);
        fill_circle(ctx, l.sub_center_x, l.sub_center_y, 2.5, col);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded(
        &self,
        factory: &ID2D1Factory1,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        artwork: &Option<ID2D1Bitmap>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let is_notch = snap.config.shape_mode == ShapeMode::MacBookNotch;
        let pad = if is_notch { 18.0 } else { 16.0 };
        let top_offset = if is_notch { 10.0 } else { 11.0 };

        // Centered minimalist segmented pill bar
        let tab_y0 = top + top_offset;
        let tab_y1 = tab_y0 + 18.0;
        let tabs = [
            (ExpandedTab::Media, HitZoneId::TabMedia, "Media"),
            (ExpandedTab::AudioMixer, HitZoneId::TabMixer, "Mixer"),
            (ExpandedTab::Agents, HitZoneId::TabAgents, "Agents"),
            (ExpandedTab::System, HitZoneId::TabSystem, "System"),
        ];
        let tw = 50.0;
        let tgap = 4.0;
        let total_tab_w = tabs.len() as f32 * tw + (tabs.len() - 1) as f32 * tgap;
        let mut tx = (left + right) * 0.5 - total_tab_w * 0.5;
        for (tab_id, zone_id, label) in tabs {
            let active = snap.tab == tab_id;
            let hovered = point_in_rect(snap.cursor_xy, tx, tab_y0, tx + tw, tab_y1);
            if active || hovered {
                let bg_a = if active { 0.12 } else { 0.06 };
                fill_round_rect(
                    ctx,
                    tx,
                    tab_y0,
                    tx + tw,
                    tab_y1,
                    9.0,
                    color(1.0, 1.0, 1.0, bg_a * alpha),
                );
            }
            let tcol = if active {
                color(1.0, 1.0, 1.0, 0.96 * alpha)
            } else {
                color(1.0, 1.0, 1.0, if hovered { 0.72 } else { 0.42 } * alpha)
            };
            draw_text(
                ctx,
                label,
                &self.font_tab,
                D2D_RECT_F {
                    left: tx,
                    top: tab_y0,
                    right: tx + tw,
                    bottom: tab_y1,
                },
                tcol,
            );
            zones.push(HitZone {
                id: zone_id,
                left: tx,
                top: tab_y0,
                right: tx + tw,
                bottom: tab_y1,
            });
            tx += tw + tgap;
        }

        // Whisper-quiet close X on top right (halo only on hover)
        let cx0 = right - pad - 18.0;
        let close_hover = point_in_rect(snap.cursor_xy, cx0, tab_y0, right - pad, tab_y1);
        if close_hover {
            fill_round_rect(
                ctx,
                cx0,
                tab_y0,
                right - pad,
                tab_y1,
                9.0,
                color(1.0, 1.0, 1.0, 0.14 * alpha),
            );
        }
        draw_close_icon(
            ctx,
            (cx0 + right - pad) * 0.5,
            (tab_y0 + tab_y1) * 0.5,
            3.6,
            color(1.0, 1.0, 1.0, if close_hover { 0.85 } else { 0.28 } * alpha),
        );
        zones.push(HitZone {
            id: HitZoneId::CollapseButton,
            left: cx0,
            top: tab_y0,
            right: right - pad,
            bottom: tab_y1,
        });

        let body_top = tab_y1 + 9.0;
        let body_left = left + pad;
        let body_right = right - pad;
        let body_bottom = bottom - 11.0;

        match snap.tab {
            ExpandedTab::Media => self.draw_tab_media(
                factory,
                ctx,
                snap,
                artwork,
                alpha,
                body_left,
                body_top,
                body_right,
                body_bottom,
                zones,
            ),
            ExpandedTab::AudioMixer => self.draw_tab_mixer(
                ctx,
                snap,
                alpha,
                body_left,
                body_top,
                body_right,
                body_bottom,
                zones,
            ),
            ExpandedTab::Agents => self.draw_tab_agents(
                ctx,
                snap,
                alpha,
                body_left,
                body_top,
                body_right,
                body_bottom,
                zones,
            ),
            ExpandedTab::System => self.draw_tab_system(
                ctx,
                snap,
                alpha,
                body_left,
                body_top,
                body_right,
                body_bottom,
                zones,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_media(
        &self,
        factory: &ID2D1Factory1,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        artwork: &Option<ID2D1Bitmap>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let base_art = 56.0;
        let art_scale = if !snap.media.active || snap.media.playing {
            1.0
        } else {
            0.90
        };
        let art_size = base_art * art_scale;
        let art_x = left + (base_art - art_size) * 0.5;
        let art_y = top + (base_art - art_size) * 0.5;
        let art_r = 12.5 * art_scale;

        if let Some(bmp) = artwork {
            // Soft localized artwork elevation shadow & subtle behind-art glow (never leaks onto pill glass)
            let acc = snap.media.accent_rgb;
            fill_round_rect(
                ctx,
                art_x - 2.0,
                art_y + 1.0,
                art_x + art_size + 2.0,
                art_y + art_size + 5.0,
                art_r + 2.0,
                color(acc[0] * 0.35, acc[1] * 0.35, acc[2] * 0.35, 0.22 * alpha),
            );
            fill_round_rect(
                ctx,
                art_x,
                art_y + 2.5,
                art_x + art_size,
                art_y + art_size + 3.5,
                art_r,
                color(0.0, 0.0, 0.0, 0.42 * alpha),
            );
            draw_rounded_bitmap(factory, ctx, bmp, art_x, art_y, art_size, art_size, art_r, alpha, 0.16);
        } else {
            fill_round_rect(
                ctx,
                art_x,
                art_y,
                art_x + art_size,
                art_y + art_size,
                art_r,
                color(0.14, 0.16, 0.21, 0.85 * alpha),
            );
            draw_stroke_round_rect(
                ctx,
                art_x,
                art_y,
                art_x + art_size,
                art_y + art_size,
                art_r,
                0.8,
                color(1.0, 1.0, 1.0, 0.16 * alpha),
            );
            let mc_x = art_x + art_size * 0.5;
            let mc_y = art_y + art_size * 0.5;
            for (i, h) in [8.0f32, 16.0, 22.0, 14.0, 9.0].into_iter().enumerate() {
                let bx = mc_x + (i as f32 - 2.0) * 5.8 - 1.2;
                fill_round_rect(
                    ctx,
                    bx,
                    mc_y - h * 0.5,
                    bx + 2.4,
                    mc_y + h * 0.5,
                    1.2,
                    color(1.0, 1.0, 1.0, 0.72 * alpha),
                );
            }
        }

        let text_left = left + base_art + 12.0;
        let spec_w = 24.0;
        let text_right = right - spec_w - 10.0;
        let title = if snap.media.active && !snap.media.title.is_empty() {
            snap.media.title.as_str()
        } else {
            "Nothing Playing"
        };
        let artist = if snap.media.active && !snap.media.artist.is_empty() {
            snap.media.artist.as_str()
        } else if snap.media.active {
            snap.media.source_app.as_str()
        } else {
            "Play audio in Spotify, Chrome, or any app"
        };

        // Line 1: Title with smooth marquee scroll when exceeding box width
        draw_marquee_text(
            &self.dwrite,
            ctx,
            title,
            &self.font_title,
            D2D_RECT_F {
                left: text_left,
                top: top + 2.0,
                right: text_right,
                bottom: top + 22.0,
            },
            snap.time_sec,
            color(1.0, 1.0, 1.0, 0.97 * alpha),
            false,
        );

        // Line 2: Artist / Channel
        draw_text(
            ctx,
            artist,
            &self.font_sub,
            D2D_RECT_F {
                left: text_left,
                top: top + 21.0,
                right: text_right,
                bottom: top + 39.0,
            },
            color(1.0, 1.0, 1.0, 0.62 * alpha),
        );

        // Line 3: Synced Lyric (brighter) or clean App Source badge (subtle)
        if snap.media.active {
            if let Some(lyric) = snap.media.current_lyric() {
                draw_text(
                    ctx,
                    lyric,
                    &self.font_small,
                    D2D_RECT_F {
                        left: text_left,
                        top: top + 39.0,
                        right: text_right,
                        bottom: top + 55.0,
                    },
                    color(1.0, 1.0, 1.0, 0.84 * alpha),
                );
            } else if !snap.media.source_app.is_empty() {
                draw_text(
                    ctx,
                    &snap.media.source_app,
                    &self.font_small,
                    D2D_RECT_F {
                        left: text_left,
                        top: top + 39.0,
                        right: text_right,
                        bottom: top + 55.0,
                    },
                    color(1.0, 1.0, 1.0, 0.42 * alpha),
                );
            }
        }

        // 5-bar mini spectrum on top right
        let bars = 5usize;
        let bw = 2.0;
        let bgap = 2.0;
        let sx0 = right - (bars as f32 * bw + (bars - 1) as f32 * bgap);
        let scol = luminous_wave_color(snap.media.accent_rgb, 0.92 * alpha);
        for i in 0..bars {
            let v = snap.audio.spectrum[(i * 4).min(23)];
            let pulse = if snap.media.playing {
                0.20 + 0.80 * v.max((snap.time_sec * 4.5 + i as f32).sin().abs() * 0.25)
            } else {
                0.15
            };
            let bh = 3.0 + pulse * 14.0;
            let x = sx0 + i as f32 * (bw + bgap);
            fill_round_rect(ctx, x, top + 24.0 - bh * 0.5, x + bw, top + 24.0 + bh * 0.5, 1.0, scol);
        }

        // Sleek 3px progress bar across full width below artwork
        let bar_y = top + 64.0;
        let dur = snap.media.duration_ms.max(1);
        let pos = snap.media.current_position_ms();
        let frac = if snap.media.duration_ms > 0 {
            (pos as f32 / dur as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar_left = left + 34.0;
        let bar_right = right - 34.0;
        let seek_hover = point_in_rect(snap.cursor_xy, bar_left, bar_y - 9.0, bar_right, bar_y + 9.0);
        let track_h = if seek_hover { 2.2 } else { 1.5 };
        fill_round_rect(
            ctx,
            bar_left,
            bar_y - track_h,
            bar_right,
            bar_y + track_h,
            track_h,
            color(1.0, 1.0, 1.0, 0.16 * alpha),
        );
        if frac > 0.005 {
            let kx = bar_left + (bar_right - bar_left) * frac;
            fill_round_rect(
                ctx,
                bar_left,
                bar_y - track_h,
                kx,
                bar_y + track_h,
                track_h,
                color(1.0, 1.0, 1.0, 0.88 * alpha),
            );
            if seek_hover {
                fill_circle(ctx, kx, bar_y, 4.5, color(1.0, 1.0, 1.0, alpha));
            }
        }
        zones.push(HitZone {
            id: HitZoneId::MediaSeekBar,
            left: bar_left,
            top: bar_y - 9.0,
            right: bar_right,
            bottom: bar_y + 9.0,
        });

        draw_text(
            ctx,
            &fmt_ms(pos),
            &self.font_small,
            D2D_RECT_F {
                left,
                top: bar_y - 8.0,
                right: bar_left - 4.0,
                bottom: bar_y + 8.0,
            },
            color(1.0, 1.0, 1.0, 0.45 * alpha),
        );
        draw_text(
            ctx,
            &fmt_ms(snap.media.duration_ms),
            &self.font_small_right,
            D2D_RECT_F {
                left: bar_right + 4.0,
                top: bar_y - 8.0,
                right,
                bottom: bar_y + 8.0,
            },
            color(1.0, 1.0, 1.0, 0.45 * alpha),
        );

        // Borderless Apple transport controls (hover halo only on hover)
        let ctrl_y = (bar_y + 26.0).min(bottom - 14.0);
        let mid_x = (left + right) * 0.5;
        let txt_col = color(1.0, 1.0, 1.0, 0.96 * alpha);

        let btns = [
            (HitZoneId::MediaPrev, mid_x - 54.0, 0u8),
            (HitZoneId::MediaToggle, mid_x, if snap.media.playing { 1 } else { 2 }),
            (HitZoneId::MediaNext, mid_x + 54.0, 3),
        ];
        for (id, cx, kind) in btns {
            let hover = point_in_rect(snap.cursor_xy, cx - 18.0, ctrl_y - 16.0, cx + 18.0, ctrl_y + 16.0);
            if hover {
                fill_circle(ctx, cx, ctrl_y, 16.0, color(1.0, 1.0, 1.0, 0.13 * alpha));
            }
            match kind {
                0 => draw_skip_icon(factory, ctx, cx, ctrl_y, false, txt_col),
                1 => draw_pause_icon(ctx, cx, ctrl_y, txt_col),
                2 => draw_play_icon(factory, ctx, cx + 1.0, ctrl_y, 7.2, txt_col),
                _ => draw_skip_icon(factory, ctx, cx, ctrl_y, true, txt_col),
            }
            zones.push(HitZone {
                id,
                left: cx - 18.0,
                top: ctrl_y - 16.0,
                right: cx + 18.0,
                bottom: ctrl_y + 16.0,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_mixer(
        &self,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        _bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let mute_rect = (left, top, left + 64.0, top + 20.0);
        let m_hover = point_in_rect(snap.cursor_xy, mute_rect.0, mute_rect.1, mute_rect.2, mute_rect.3);
        fill_round_rect(
            ctx,
            mute_rect.0,
            mute_rect.1,
            mute_rect.2,
            mute_rect.3,
            9.0,
            color(
                1.0,
                1.0,
                1.0,
                (if snap.audio.master_muted { 0.22 } else { 0.10 } + if m_hover { 0.08 } else { 0.0 }) * alpha,
            ),
        );
        draw_text(
            ctx,
            if snap.audio.master_muted { "Muted" } else { "Master" },
            &self.font_small_center,
            D2D_RECT_F {
                left: mute_rect.0,
                top: mute_rect.1,
                right: mute_rect.2,
                bottom: mute_rect.3,
            },
            color(1.0, 1.0, 1.0, 0.94 * alpha),
        );
        zones.push(HitZone {
            id: HitZoneId::MasterMute,
            left: mute_rect.0,
            top: mute_rect.1,
            right: mute_rect.2,
            bottom: mute_rect.3,
        });

        let bar_l = left + 74.0;
        let bar_r = right - 38.0;
        let bar_cy = top + 10.0;
        let m_bar_hover = point_in_rect(snap.cursor_xy, bar_l, bar_cy - 9.0, bar_r, bar_cy + 9.0);
        fill_round_rect(
            ctx,
            bar_l,
            bar_cy - 2.5,
            bar_r,
            bar_cy + 2.5,
            2.5,
            color(1.0, 1.0, 1.0, 0.16 * alpha),
        );
        let m_fill = if snap.audio.master_muted {
            0.0
        } else {
            snap.audio.master_volume.clamp(0.0, 1.0)
        };
        if m_fill > 0.01 {
            let kx = bar_l + (bar_r - bar_l) * m_fill;
            fill_round_rect(
                ctx,
                bar_l,
                bar_cy - 2.5,
                kx,
                bar_cy + 2.5,
                2.5,
                color(0.96, 0.98, 1.0, 0.94 * alpha),
            );
            if m_bar_hover {
                fill_circle(ctx, kx, bar_cy, 4.8, color(1.0, 1.0, 1.0, alpha));
            }
        }
        zones.push(HitZone {
            id: HitZoneId::MasterVolumeBar,
            left: bar_l,
            top: bar_cy - 9.0,
            right: bar_r,
            bottom: bar_cy + 9.0,
        });
        draw_text(
            ctx,
            &format!("{}%", (snap.audio.master_volume * 100.0).round() as u32),
            &self.font_small_right,
            D2D_RECT_F {
                left: bar_r + 4.0,
                top,
                right,
                bottom: top + 20.0,
            },
            color(1.0, 1.0, 1.0, 0.68 * alpha),
        );

        let mut y = top + 27.0;
        if snap.audio.sessions.is_empty() {
            draw_text(
                ctx,
                "No active per-app audio sessions",
                &self.font_sub,
                D2D_RECT_F {
                    left,
                    top: y + 8.0,
                    right,
                    bottom: y + 28.0,
                },
                color(1.0, 1.0, 1.0, 0.50 * alpha),
            );
            return;
        }
        for sess in snap.audio.sessions.iter().take(4) {
            draw_text(
                ctx,
                &sess.name,
                &self.font_small,
                D2D_RECT_F {
                    left,
                    top: y,
                    right: left + 68.0,
                    bottom: y + 18.0,
                },
                color(1.0, 1.0, 1.0, 0.85 * alpha),
            );
            let cy = y + 9.0;
            let a_hover = point_in_rect(snap.cursor_xy, bar_l, cy - 8.0, bar_r, cy + 8.0);
            fill_round_rect(
                ctx,
                bar_l,
                cy - 2.0,
                bar_r,
                cy + 2.0,
                2.0,
                color(1.0, 1.0, 1.0, 0.15 * alpha),
            );
            let v = if sess.muted { 0.0 } else { sess.volume.clamp(0.0, 1.0) };
            if v > 0.01 {
                let kx = bar_l + (bar_r - bar_l) * v;
                fill_round_rect(
                    ctx,
                    bar_l,
                    cy - 2.0,
                    kx,
                    cy + 2.0,
                    2.0,
                    color(1.0, 1.0, 1.0, 0.86 * alpha),
                );
                if a_hover {
                    fill_circle(ctx, kx, cy, 4.2, color(1.0, 1.0, 1.0, alpha));
                }
            }
            zones.push(HitZone {
                id: HitZoneId::AppVolumeBar(sess.pid),
                left: bar_l,
                top: cy - 8.0,
                right: bar_r,
                bottom: cy + 8.0,
            });
            draw_text(
                ctx,
                &format!("{}%", (sess.volume * 100.0).round() as u32),
                &self.font_small_right,
                D2D_RECT_F {
                    left: bar_r + 4.0,
                    top: y,
                    right,
                    bottom: y + 18.0,
                },
                color(1.0, 1.0, 1.0, 0.56 * alpha),
            );
            y += 20.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_agents(
        &self,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        _bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let mut y = top;
        if let Some(perm) = &snap.agents.pending_permission {
            fill_round_rect(
                ctx,
                left,
                y,
                right,
                y + 44.0,
                10.0,
                color(1.0, 0.65, 0.15, 0.18 * alpha),
            );
            draw_text(
                ctx,
                &format!("{}: {}", perm.agent.label(), perm.tool_name),
                &self.font_small,
                D2D_RECT_F {
                    left: left + 10.0,
                    top: y + 3.0,
                    right: right - 120.0,
                    bottom: y + 21.0,
                },
                color(1.0, 0.90, 0.68, 0.98 * alpha),
            );
            draw_text(
                ctx,
                &perm.summary,
                &self.font_small,
                D2D_RECT_F {
                    left: left + 10.0,
                    top: y + 20.0,
                    right: right - 120.0,
                    bottom: y + 39.0,
                },
                color(1.0, 1.0, 1.0, 0.78 * alpha),
            );

            let allow_l = right - 114.0;
            let deny_l = right - 58.0;
            let allow_h = point_in_rect(snap.cursor_xy, allow_l, y + 9.0, allow_l + 50.0, y + 35.0);
            let deny_h = point_in_rect(snap.cursor_xy, deny_l, y + 9.0, deny_l + 50.0, y + 35.0);
            fill_round_rect(
                ctx,
                allow_l,
                y + 9.0,
                allow_l + 50.0,
                y + 35.0,
                9.0,
                color(0.18, 0.82, 0.44, if allow_h { 1.0 } else { 0.86 } * alpha),
            );
            draw_text(
                ctx,
                "Allow",
                &self.font_small_center,
                D2D_RECT_F {
                    left: allow_l,
                    top: y + 9.0,
                    right: allow_l + 50.0,
                    bottom: y + 35.0,
                },
                color(1.0, 1.0, 1.0, alpha),
            );
            zones.push(HitZone {
                id: HitZoneId::PermissionAllow,
                left: allow_l,
                top: y + 9.0,
                right: allow_l + 50.0,
                bottom: y + 35.0,
            });

            fill_round_rect(
                ctx,
                deny_l,
                y + 9.0,
                deny_l + 50.0,
                y + 35.0,
                9.0,
                color(0.92, 0.28, 0.30, if deny_h { 1.0 } else { 0.86 } * alpha),
            );
            draw_text(
                ctx,
                "Deny",
                &self.font_small_center,
                D2D_RECT_F {
                    left: deny_l,
                    top: y + 9.0,
                    right: deny_l + 50.0,
                    bottom: y + 35.0,
                },
                color(1.0, 1.0, 1.0, alpha),
            );
            zones.push(HitZone {
                id: HitZoneId::PermissionDeny,
                left: deny_l,
                top: y + 9.0,
                right: deny_l + 50.0,
                bottom: y + 35.0,
            });
            y += 50.0;
        }

        if snap.agents.sessions.is_empty() {
            draw_text(
                ctx,
                "Watching Claude Code / Codex / Antigravity",
                &self.font_sub,
                D2D_RECT_F {
                    left,
                    top: y + 6.0,
                    right,
                    bottom: y + 26.0,
                },
                color(1.0, 1.0, 1.0, 0.66 * alpha),
            );
            draw_text(
                ctx,
                &format!("HMAC hook: http://127.0.0.1:{}/hook", snap.config.hook_port),
                &self.font_small,
                D2D_RECT_F {
                    left,
                    top: y + 28.0,
                    right,
                    bottom: y + 46.0,
                },
                color(0.68, 0.86, 1.0, 0.62 * alpha),
            );
            return;
        }

        for sess in snap.agents.sessions.iter().take(2) {
            let dot_col = match sess.status {
                AgentStatus::Working => color(0.32, 0.82, 1.0, alpha),
                AgentStatus::Waiting => color(1.0, 0.72, 0.20, alpha),
                AgentStatus::Done => color(0.24, 0.88, 0.48, alpha),
                AgentStatus::Error => color(0.95, 0.30, 0.30, alpha),
            };
            fill_circle(ctx, left + 5.0, y + 10.0, 3.5, dot_col);
            draw_text(
                ctx,
                &format!("{} · {}", sess.kind.label(), sess.workspace),
                &self.font_small,
                D2D_RECT_F {
                    left: left + 14.0,
                    top: y,
                    right: right - 44.0,
                    bottom: y + 18.0,
                },
                color(1.0, 1.0, 1.0, 0.92 * alpha),
            );
            draw_text(
                ctx,
                &sess.last_action,
                &self.font_small,
                D2D_RECT_F {
                    left: left + 14.0,
                    top: y + 16.0,
                    right,
                    bottom: y + 32.0,
                },
                color(1.0, 1.0, 1.0, 0.56 * alpha),
            );
            y += 34.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_system(
        &self,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        _bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let bat_str = if snap.battery.has_battery {
            format!(
                "Battery: {}% ({})",
                snap.battery.percent,
                if snap.battery.charging {
                    "Charging"
                } else if snap.battery.on_ac {
                    "AC"
                } else {
                    "Discharging"
                }
            )
        } else {
            "Power: Desktop AC".to_string()
        };
        let priv_str = format!(
            "Mic: {}   |   Cam: {}",
            snap.privacy.mic_app.as_deref().unwrap_or("Off"),
            snap.privacy.cam_app.as_deref().unwrap_or("Off")
        );
        draw_text(
            ctx,
            &bat_str,
            &self.font_small,
            D2D_RECT_F {
                left,
                top,
                right,
                bottom: top + 18.0,
            },
            color(1.0, 1.0, 1.0, 0.88 * alpha),
        );
        draw_text(
            ctx,
            &priv_str,
            &self.font_small,
            D2D_RECT_F {
                left,
                top: top + 19.0,
                right,
                bottom: top + 37.0,
            },
            color(1.0, 1.0, 1.0, 0.62 * alpha),
        );

        let py0 = top + 44.0;
        let py1 = py0 + 24.0;
        let py2 = py1 + 7.0;
        let py3 = py2 + 24.0;
        let gap = 7.0;
        let w2 = ((right - left) - gap) / 2.0;

        let shape_lbl = match snap.config.shape_mode {
            ShapeMode::FloatingPill => "Shape: Floating Pill",
            ShapeMode::MacBookNotch => "Shape: MacBook Notch",
        };
        let mat_lbl = match snap.config.material_mode {
            MaterialMode::LiquidGlass => "Style: Liquid Glass",
            MaterialMode::Obsidian => "Style: Obsidian",
        };
        let cap_lbl = if !snap.config.live_backdrop_capture {
            "Glass: Wallpaper"
        } else if snap.live_capture_active {
            "Glass: Live Optical"
        } else {
            "Glass: Wallpaper (FB)"
        };
        let drop_lbl = if snap.config.auto_hide_when_idle {
            "Auto-Hide Drop: ON"
        } else {
            "Auto-Hide Drop: OFF"
        };

        let items = [
            (HitZoneId::ToggleShape, shape_lbl, left, py0, left + w2, py1),
            (HitZoneId::ToggleMaterial, mat_lbl, left + w2 + gap, py0, right, py1),
            (HitZoneId::ToggleLiveCapture, cap_lbl, left, py2, left + w2, py3),
            (HitZoneId::ToggleAutoHide, drop_lbl, left + w2 + gap, py2, right, py3),
        ];
        for (id, lbl, x0, y0, x1, y1) in items {
            let hover = point_in_rect(snap.cursor_xy, x0, y0, x1, y1);
            fill_round_rect(
                ctx,
                x0,
                y0,
                x1,
                y1,
                10.0,
                color(1.0, 1.0, 1.0, if hover { 0.20 } else { 0.11 } * alpha),
            );
            draw_text(
                ctx,
                lbl,
                &self.font_small_center,
                D2D_RECT_F {
                    left: x0 + 4.0,
                    top: y0,
                    right: x1 - 4.0,
                    bottom: y1,
                },
                color(1.0, 1.0, 1.0, 0.94 * alpha),
            );
            zones.push(HitZone {
                id,
                left: x0,
                top: y0,
                right: x1,
                bottom: y1,
            });
        }
    }
}

fn luminous_wave_color(rgb: [f32; 3], alpha: f32) -> D2D1_COLOR_F {
    let r = (rgb[0] * 0.35 + 0.65).clamp(0.76, 1.0);
    let g = (rgb[1] * 0.35 + 0.65).clamp(0.76, 1.0);
    let b = (rgb[2] * 0.35 + 0.65).clamp(0.76, 1.0);
    color(r, g, b, alpha)
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_bitmap(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    bmp: &ID2D1Bitmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    alpha: f32,
    border_alpha: f32,
) {
    let dest = D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: dest,
        radiusX: r,
        radiusY: r,
    };
    if let Ok(geom) = unsafe { factory.CreateRoundedRectangleGeometry(&rr) } {
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: dest,
            geometricMask: ManuallyDrop::new(Some(geom.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            ctx.PushLayer(&params, None);
            ctx.DrawBitmap(
                bmp,
                Some(&dest),
                alpha,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
            ctx.PopLayer();
        }
    } else {
        unsafe {
            ctx.DrawBitmap(
                bmp,
                Some(&dest),
                alpha,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
    }
    if border_alpha > 0.01 {
        draw_stroke_round_rect(
            ctx,
            x,
            y,
            x + w,
            y + h,
            r,
            0.8,
            color(1.0, 1.0, 1.0, border_alpha * alpha),
        );
    }
}

fn draw_play_icon(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    c: D2D1_COLOR_F,
) {
    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return;
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return;
    };
    let Some(b) = brush(ctx, c) else {
        return;
    };
    unsafe {
        sink.BeginFigure(
            Vector2 {
                X: cx - r * 0.55,
                Y: cy - r * 0.85,
            },
            D2D1_FIGURE_BEGIN_FILLED,
        );
        sink.AddLine(Vector2 {
            X: cx + r * 0.95,
            Y: cy,
        });
        sink.AddLine(Vector2 {
            X: cx - r * 0.55,
            Y: cy + r * 0.85,
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        ctx.FillGeometry(&path, &b, None);
    }
}

fn draw_pause_icon(ctx: &ID2D1DeviceContext, cx: f32, cy: f32, c: D2D1_COLOR_F) {
    fill_round_rect(ctx, cx - 5.2, cy - 6.0, cx - 1.5, cy + 6.0, 1.2, c);
    fill_round_rect(ctx, cx + 1.5, cy - 6.0, cx + 5.2, cy + 6.0, 1.2, c);
}

fn draw_skip_icon(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    next: bool,
    c: D2D1_COLOR_F,
) {
    let dir = if next { 1.0f32 } else { -1.0f32 };
    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return;
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return;
    };
    let Some(b) = brush(ctx, c) else {
        return;
    };
    unsafe {
        sink.BeginFigure(
            Vector2 {
                X: cx - 5.2 * dir,
                Y: cy - 4.6,
            },
            D2D1_FIGURE_BEGIN_FILLED,
        );
        sink.AddLine(Vector2 {
            X: cx + 2.4 * dir,
            Y: cy,
        });
        sink.AddLine(Vector2 {
            X: cx - 5.2 * dir,
            Y: cy + 4.6,
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        ctx.FillGeometry(&path, &b, None);
    }
    let bar_x = if next { cx + 3.0 } else { cx - 5.0 };
    fill_round_rect(ctx, bar_x, cy - 4.6, bar_x + 2.0, cy + 4.6, 0.9, c);
}

fn draw_close_icon(ctx: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
    if let Some(b) = brush(ctx, c) {
        unsafe {
            ctx.DrawLine(
                Vector2 { X: cx - r, Y: cy - r },
                Vector2 { X: cx + r, Y: cy + r },
                &b,
                1.4,
                None,
            );
            ctx.DrawLine(
                Vector2 { X: cx + r, Y: cy - r },
                Vector2 { X: cx - r, Y: cy + r },
                &b,
                1.4,
                None,
            );
        }
    }
}

fn draw_battery_glyph(
    ctx: &ID2D1DeviceContext,
    x: f32,
    cy: f32,
    percent: u8,
    charging: bool,
    alpha: f32,
) {
    let bw = 14.0;
    let bh = 8.0;
    let y0 = cy - bh * 0.5;
    draw_stroke_round_rect(ctx, x, y0, x + bw, y0 + bh, 2.2, 1.0, color(1.0, 1.0, 1.0, 0.72 * alpha));
    fill_round_rect(
        ctx,
        x + bw + 0.8,
        cy - 1.8,
        x + bw + 2.1,
        cy + 1.8,
        0.6,
        color(1.0, 1.0, 1.0, 0.65 * alpha),
    );
    let fill_col = if charging {
        color(0.28, 0.92, 0.48, 0.95 * alpha)
    } else if percent <= 20 {
        color(1.0, 0.34, 0.32, 0.95 * alpha)
    } else {
        color(0.95, 0.98, 1.0, 0.92 * alpha)
    };
    let frac = (percent as f32 / 100.0).clamp(0.10, 1.0);
    fill_round_rect(
        ctx,
        x + 1.8,
        y0 + 1.8,
        x + 1.8 + (bw - 3.6) * frac,
        y0 + bh - 1.8,
        1.0,
        fill_col,
    );
}

fn point_in_rect(pt: [f32; 2], l: f32, t: f32, r: f32, b: f32) -> bool {
    pt[0] >= l && pt[0] <= r && pt[1] >= t && pt[1] <= b
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn brush(ctx: &ID2D1DeviceContext, c: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { ctx.CreateSolidColorBrush(&c, None) }.ok()
}

fn fill_round_rect(
    ctx: &ID2D1DeviceContext,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    radius: f32,
    c: D2D1_COLOR_F,
) {
    if right <= left || bottom <= top {
        return;
    }
    if let Some(b) = brush(ctx, c) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            ctx.FillRoundedRectangle(&rr, &b);
        }
    }
}

fn draw_stroke_round_rect(
    ctx: &ID2D1DeviceContext,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    radius: f32,
    stroke: f32,
    c: D2D1_COLOR_F,
) {
    if right <= left || bottom <= top {
        return;
    }
    if let Some(b) = brush(ctx, c) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            ctx.DrawRoundedRectangle(&rr, &b, stroke, None);
        }
    }
}

fn fill_circle(ctx: &ID2D1DeviceContext, x: f32, y: f32, r: f32, c: D2D1_COLOR_F) {
    if let Some(b) = brush(ctx, c) {
        let e = D2D1_ELLIPSE {
            point: Vector2 { X: x, Y: y },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            ctx.FillEllipse(&e, &b);
        }
    }
}

fn draw_circle_stroke(
    ctx: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    r: f32,
    stroke: f32,
    c: D2D1_COLOR_F,
) {
    if let Some(b) = brush(ctx, c) {
        let e = D2D1_ELLIPSE {
            point: Vector2 { X: x, Y: y },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            ctx.DrawEllipse(&e, &b, stroke, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_marquee_text(
    dwrite: &IDWriteFactory,
    ctx: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    time_sec: f32,
    c: D2D1_COLOR_F,
    center_when_fit: bool,
) {
    let box_w = rect.right - rect.left;
    if text.is_empty() || box_w <= 8.0 || rect.bottom <= rect.top {
        return;
    }
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let measured_w = unsafe { dwrite.CreateTextLayout(&utf16, fmt, 4000.0, rect.bottom - rect.top) }
        .ok()
        .and_then(|layout| {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { layout.GetMetrics(&mut m) }
                .ok()
                .map(|_| m.widthIncludingTrailingWhitespace)
        })
        .unwrap_or(0.0);

    if measured_w <= box_w - 1.0 {
        let start_x = if center_when_fit {
            rect.left + ((box_w - measured_w) * 0.5).max(0.0)
        } else {
            rect.left
        };
        let draw_rect = D2D_RECT_F {
            left: start_x,
            top: rect.top,
            right: (start_x + measured_w + 4.0).min(rect.right),
            bottom: rect.bottom,
        };
        draw_text(ctx, text, fmt, draw_rect, c);
        return;
    }

    // Apple-style seamless continuous dual-copy marquee ticker
    let gap = 36.0f32;
    let loop_dist = measured_w + gap;
    let speed = 24.0f32;
    let pause_start = 2.0f32;
    let scroll_dur = (loop_dist / speed).max(1.2);
    let cycle = pause_start + scroll_dur;
    let phase = time_sec % cycle;
    let offset_x = if phase < pause_start {
        0.0
    } else {
        -(phase - pause_start) * speed
    };

    if let Some(b) = brush(ctx, c) {
        unsafe {
            ctx.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            for copy_idx in 0..2 {
                let x0 = rect.left + offset_x + copy_idx as f32 * loop_dist;
                if x0 > rect.right || x0 + measured_w + 16.0 < rect.left {
                    continue;
                }
                let shifted = D2D_RECT_F {
                    left: x0,
                    top: rect.top,
                    right: x0 + measured_w + 16.0,
                    bottom: rect.bottom,
                };
                ctx.DrawText(
                    &utf16,
                    fmt,
                    &shifted,
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            ctx.PopAxisAlignedClip();
        }
    }
}

fn draw_text(
    ctx: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    c: D2D1_COLOR_F,
) {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    if let Some(b) = brush(ctx, c) {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            ctx.DrawText(
                &utf16,
                fmt,
                &rect,
                &b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fmt_ms(ms: i64) -> String {
    let total = (ms.max(0) / 1000) as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m:02}:{s:02}")
}
