use anyhow::Result;
mod notes;
mod clocks;
mod tab_icon;
pub mod flyout;
use tab_icon::{ICON_SIZE, TabIcon};
use island_core::{
    AgentState, AgentStatus, AudioState, BatteryState, BrightnessState, ClipEntry, Config,
    ExpandedTab, HitZone, HitZoneId, IslandMode, MaterialMode, MediaState, PaletteState,
    PillLayout, PomodoroState, PrivacyState, ShapeMode, ShelfItem, ToastState, ToolPage, ToolsSubTab,
};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, ID2D1Bitmap,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows_core::w;
use windows_numerics::{Matrix3x2, Vector2};

mod camera;
mod hardware;
mod quick;
mod preferences;
mod actions;
use actions::Glyph;
use island_core::geometry::SettingsPage;
pub const VOLUME_FOOTER_HEIGHT: f32 = 26.0;
pub const UPDATE_FOOTER_HEIGHT: f32 = 50.0;

pub struct UiSnapshot<'a> {
    pub mode: IslandMode,
    pub tab: ExpandedTab,
    pub tools_sub: ToolsSubTab,
    pub hardware: Option<&'a island_core::hardware::Stats>,
    pub drive_page: usize,
    pub booth: &'a island_core::booth::View,
    pub tool_page: ToolPage,
    pub note_focused: bool,
    pub note_selection: (u32, u32),
    pub note_preview: Option<(&'a str, u32)>,
    pub notes: &'a island_core::notes::Notes,
    pub expand_t: f32,
    pub compact_t: f32,
    pub drop_opacity: f32,
    pub yield_fade: f32,
    pub time_sec: f32,
    pub dt_sec: f32,
    pub cursor_xy: [f32; 2],
    pub layout: &'a PillLayout,
    pub config: &'a Config,
    pub locale: &'a island_core::i18n::Locale,
    pub media: &'a MediaState,
    pub audio: &'a AudioState,
    pub outputs: &'a island_core::audio_output::OutputPanel,
    pub privacy: &'a PrivacyState,
    pub mic_muted: Option<bool>,
    pub caffeine: Option<u16>,
    pub awake_seconds: Option<u32>,
    pub update_version: Option<&'a str>,
    pub download_percent: Option<u8>,
    pub idle_time: &'a str,
    pub idle_date: &'a str,
    pub settings: SettingsPage,
    pub quick_open: bool,
    pub edge: Option<island_core::quick::Edge>,
    pub quick_stats: Option<&'a island_core::hardware::Stats>,
    pub shortcut_error: bool,
    pub weather: Option<(i16, u8)>,
    pub battery: &'a BatteryState,
    pub brightness: &'a BrightnessState,
    pub brightness_pending: bool,
    pub startup_pending: bool,
    pub agents: &'a AgentState,
    pub shelf: &'a [ShelfItem],
    pub selected_files: &'a [u64],
    pub shelf_zip_busy: bool,
    pub image_busy: bool,
    pub export_feedback: Option<&'static str>,
    pub qr: Option<&'a island_core::state::QrView>,
    pub drop_count: u32,
    pub suction: Option<island_core::shelf::SuctionAnimState>,
    pub clips: &'a [ClipEntry],
    pub stopwatch_running: bool,
    pub stopwatch_secs: u64,
    pub pomodoro: &'a PomodoroState,
    pub palette: &'a PaletteState,
    pub toast: Option<&'a ToastState>,
    pub toast_elapsed: f32,
    pub notice: Option<&'a island_core::notification::Notice>,
    pub expanded_update: Option<&'a island_core::notification::Notice>,
    pub notice_elapsed: f32,
    pub copy_feedback: Option<bool>,
    pub active_drag_id: Option<HitZoneId>,
    pub keyboard_focus: Option<HitZoneId>,
    pub slider_motion: island_core::spring::SliderMotion,
    pub live_capture_active: bool,
    pub volume_hud_alpha: f32,
}

struct CachedLayout {
    text: String,
    format: IDWriteTextFormat,
    width: f32,
    height: f32,
    layout: IDWriteTextLayout,
}

struct DrawContext<'a> {
    device: &'a ID2D1DeviceContext,
    dwrite: &'a IDWriteFactory,
    layouts: &'a std::cell::RefCell<Vec<CachedLayout>>,
    scrolling: &'a std::cell::Cell<bool>,
    gradients: &'a Gradients,
    solid: &'a ID2D1SolidColorBrush,
}

impl std::ops::Deref for DrawContext<'_> {
    type Target = ID2D1DeviceContext;

    fn deref(&self) -> &Self::Target {
        self.device
    }
}

impl DrawContext<'_> {
    fn layout(&self, text: &str, fmt: &IDWriteTextFormat, width: f32, height: f32)
        -> Option<IDWriteTextLayout>
    {
        let mut cache = self.layouts.borrow_mut();
        if let Some(index) = cache.iter().rposition(|item| {
            item.width == width && item.height == height && item.format == *fmt && item.text == text
        }) {
            let item = cache.remove(index);
            let layout = item.layout.clone();
            cache.push(item);
            return Some(layout);
        }

        let utf16: Vec<_> = text.encode_utf16().collect();
        let layout = unsafe { self.dwrite.CreateTextLayout(&utf16, fmt, width, height) }.ok()?;
        if cache.len() == 64 {
            cache.remove(0);
        }
        cache.push(CachedLayout {
            text: text.to_owned(),
            format: fmt.clone(),
            width,
            height,
            layout: layout.clone(),
        });
        Some(layout)
    }
}

// Only the visible page and the most recently visited thumbnails need GPU storage.
const THUMBNAIL_LIMIT: usize = 6;
fn thumbnail<T: Clone>(cache: &mut Vec<(u64, T)>, id: u64, create: impl FnOnce() -> Option<T>) -> Option<T> {
    let item = if let Some(index) = cache.iter().position(|entry| entry.0 == id) {
        cache.remove(index)
    } else {
        let bitmap = create()?;
        if cache.len() == THUMBNAIL_LIMIT { cache.remove(0); }
        (id, bitmap)
    };
    let bitmap = item.1.clone();
    cache.push(item);
    Some(bitmap)
}

pub struct UiPass {
    pub(crate) camera: std::cell::RefCell<Option<camera::Preview>>,
    gradients: Gradients,
    pub(crate) scrolling: std::cell::Cell<bool>,
    note_line: std::cell::RefCell<Option<(IDWriteTextLayout, f32, f32)>>,
    presented_line: Option<(IDWriteTextLayout, f32, f32)>,
    note_scroll: std::cell::Cell<f32>,
    layouts: std::cell::RefCell<Vec<CachedLayout>>,
    solid: Option<ID2D1SolidColorBrush>,
    dwrite: IDWriteFactory,
    font_title: IDWriteTextFormat,
    font_compact_title: IDWriteTextFormat,
    font_timer: IDWriteTextFormat,
    font_sub: IDWriteTextFormat,
    font_small: IDWriteTextFormat,
    font_small_center: IDWriteTextFormat,
    font_speaker: IDWriteTextFormat,
    font_small_right: IDWriteTextFormat,
    font_tab: IDWriteTextFormat,
    quick_audio: std::cell::OnceCell<Option<TabIcon>>,
    actions: actions::Icons,
    system_icon: std::cell::OnceCell<Option<TabIcon>>,
    output_icons: [std::cell::OnceCell<Option<TabIcon>>; 5],
    tool_icons: [std::cell::OnceCell<Option<TabIcon>>; 6],
    thumbnails: std::cell::RefCell<Vec<(u64, ID2D1Bitmap)>>,
    qr_cache: std::cell::RefCell<Option<(Vec<bool>, ID2D1Bitmap)>>,
    artwork_cache: Option<(u64, ID2D1Bitmap)>,
    pub(crate) update_logo: Option<ID2D1Bitmap>,
    vinyl_angle_deg: f32,
}

impl UiPass {
    pub(crate) fn retain_thumbnails(&mut self, clips: &[ClipEntry]) {
        self.thumbnails.get_mut().retain(|(id, _)| {
            clips.iter().any(|clip| clip.id == *id && clip.image.is_some())
        });
    }

    pub(crate) fn retain_artwork(&mut self, revision: u64) {
        if self.artwork_cache.as_ref().is_some_and(|(rev, _)| *rev != revision) {
            self.artwork_cache = None;
        }
    }

    pub(crate) fn clear_text_cache(&mut self) {
        self.layouts.get_mut().clear();
    }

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

        let font_speaker = unsafe {
            let fmt = dwrite.CreateTextFormat(
                w!("Segoe MDL2 Assets"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, 14.0, w!("en-us"),
            )?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt
        };

        Ok(Self {
            camera: Default::default(),
            font_speaker,
            note_line: Default::default(),
            presented_line: None,
            note_scroll: Default::default(),
            gradients: Default::default(),
            scrolling: Default::default(),
            layouts: std::cell::RefCell::new(Vec::with_capacity(64)),
            solid: None,
            actions: Default::default(),
            system_icon: Default::default(),
            output_icons: Default::default(),
            tool_icons: Default::default(),
            quick_audio: Default::default(),
            dwrite: dwrite.clone(),
            font_title: mk(14.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_compact_title: mk(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            font_timer: mk(26.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_sub: mk(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_small: mk(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            font_small_center: mk(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
            font_small_right: mk(10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, true)?,
            font_tab: mk(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
            thumbnails: std::cell::RefCell::default(),
            qr_cache: Default::default(),
            artwork_cache: None,
            update_logo: None,
            vinyl_angle_deg: 0.0,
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
        self.artwork_cache = None;
        let rgba = media.artwork_rgba.as_ref()?;
        let bmp_base = Self::bitmap(ctx, rgba, media.artwork_w, media.artwork_h)?;
        tracing::info!("Direct2D artwork ready (revision {})", media.artwork_rev);
        self.artwork_cache = Some((media.artwork_rev, bmp_base.clone()));
        Some(bmp_base)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_update_text(
        &self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, notice: &island_core::notification::Notice,
        x: f32, cy: f32, end: f32, opacity: f32,
    ) {
        if let Some(logo) = &self.update_logo {
            let rect = D2D_RECT_F { left: x, top: cy - 16.0, right: x + 84.0, bottom: cy + 16.0 };
            unsafe { ctx.DrawBitmap(logo, Some(&rect), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None); }
        }
        let text_x = if self.update_logo.is_some() { x + 96.0 } else { x };
        let (title, body) = notice.update_text(snap.locale);
        let has_body = !body.is_empty();
        let text_y = cy - if has_body { 25.0 } else { 17.0 };
        let section = format!("{} · v{}", snap.locale.t("update_label"), env!("CARGO_PKG_VERSION"));
        draw_text(ctx, &section, &self.font_small,
            D2D_RECT_F { left: text_x, top: text_y, right: end, bottom: text_y + 16.0 },
            color(1.0, 1.0, 1.0, 0.63 * opacity));
        draw_text(ctx, &title, &self.font_title,
            D2D_RECT_F { left: text_x, top: text_y + 16.0, right: end, bottom: text_y + 36.0 },
            color(1.0, 1.0, 1.0, 0.96 * opacity));
        if has_body {
            draw_marquee_text(ctx, body, &self.font_small,
                D2D_RECT_F { left: text_x, top: text_y + 36.0, right: end, bottom: text_y + 54.0 },
                snap.notice_elapsed, color(1.0, 1.0, 1.0, 0.72 * opacity), false);
        }
    }

    fn draw_expanded_update(
        &self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, notice: &island_core::notification::Notice,
        bounds: D2D_RECT_F, opacity: f32, zones: &mut Vec<HitZone>,
    ) {
        let D2D_RECT_F { left, top, right, bottom } = bounds;
        let cy = (top + bottom) * 0.5;
        fill_round_rect(ctx, left, top, right, bottom, 12.0, color(1.0, 1.0, 1.0, 0.09 * opacity));
        self.draw_update_text(ctx, snap, notice, left + 10.0, cy, right - 33.0, opacity);
        let close = HitZone {
            id: HitZoneId::DismissNotification(notice.id), left: right - 30.0,
            top: cy - 13.0, right: right - 4.0, bottom: cy + 13.0,
        };
        let hover = close.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
        fill_circle(ctx, right - 17.0, cy, 10.0,
            color(1.0, 1.0, 1.0, if hover { 0.24 } else { 0.10 } * opacity));
        draw_close_icon(ctx, right - 17.0, cy, 3.3, color(1.0, 1.0, 1.0, 0.90 * opacity));
        zones.push(HitZone { id: HitZoneId::OpenNotification(notice.id), left, top, right, bottom });
        zones.push(close);
    }

    fn load_update_logo(ctx: &ID2D1DeviceContext) -> Option<ID2D1Bitmap> {
        let source = image::load_from_memory_with_format(
            include_bytes!("../../../docs/assets/pillfer-logo.png"),
            image::ImageFormat::Png,
        ).ok()?.into_rgba8();
        let (mut left, mut top, mut right, mut bottom) = (source.width(), source.height(), 0, 0);
        for (x, y, pixel) in source.enumerate_pixels() {
            if pixel[3] != 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
        if right <= left || bottom <= top { return None; }
        let mark = image::imageops::crop_imm(&source, left, top, right - left, bottom - top);
        let mark = image::imageops::resize(&*mark, 168, 64, image::imageops::FilterType::Lanczos3);
        Self::bitmap(ctx, mark.as_raw(), mark.width(), mark.height())
    }

    fn bitmap(ctx: &ID2D1DeviceContext, rgba: &[u8], width: u32, height: u32) -> Option<ID2D1Bitmap> {
        if width == 0 || height == 0 || width.checked_mul(height)?.checked_mul(4)? as usize != rgba.len() {
            return None;
        }
        // Opaque covers already have premultiplied RGB. Upload them directly.
        let mut premul = std::borrow::Cow::Borrowed(rgba);
        if rgba.chunks_exact(4).any(|pixel| pixel[3] != 255) {
            for pixel in premul.to_mut().chunks_exact_mut(4) {
                let alpha = pixel[3] as u16;
                for channel in &mut pixel[..3] {
                    *channel = (*channel as u16 * alpha / 255) as u8;
                }
            }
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
                    width,
                    height,
                },
                Some(premul.as_ptr() as *const c_void),
                width * 4,
                &props,
            )
        }
        .ok()?;
        let bmp_base: ID2D1Bitmap = bmp.into();
        Some(bmp_base)
    }

    pub fn render(
        &mut self,
        factory: &ID2D1Factory1,
        ctx: &ID2D1DeviceContext,
        snap: &UiSnapshot<'_>,
        zones: &mut Vec<HitZone>,
    ) -> Result<()> {
        if snap.media.active && snap.media.playing {
            self.vinyl_angle_deg = (self.vinyl_angle_deg + snap.dt_sec.clamp(0.0, 0.05) * 24.0) % 360.0;
        }
        self.scrolling.set(false);
        zones.clear();
        self.note_line.get_mut().take();
        if self.presented_line.is_none() {
            self.note_scroll.set(0.);
        }
        let l = snap.layout;
        let left = l.center_x + l.reach_x - l.width * 0.5;
        let right = l.center_x + l.reach_x + l.width * 0.5;
        let top = l.top_y + l.reach_y;
        let bottom = l.top_y + l.reach_y + l.height;
        let master_alpha = (snap.yield_fade * snap.drop_opacity).clamp(0.0, 1.0);
        if master_alpha <= 0.02 || bottom <= 2.0 {
            return Ok(());
        }

        let receiving = snap.drop_count > 0 || snap.suction.is_some_and(|anim| anim.receiving());
        if !receiving {
            // A press in a gap or on a fading-in shortcut must not expand
            // the default tab. Only the compact header keeps that action.
            let bottom = if snap.quick_open && snap.notice.is_none() && snap.volume_hud_alpha <= 0.05 {
                bottom.min(top + island_core::quick::HEADER_HEIGHT)
            } else { bottom };
            zones.push(HitZone { id: HitZoneId::IslandBody, left, top, right, bottom });
        }

        if snap.qr.is_none() { self.qr_cache.get_mut().take(); }
        let artwork_bmp = self.ensure_artwork(ctx, snap.media);
        if (snap.expanded_update.is_some() || snap.notice.is_some_and(|notice| notice.is_pillfer_update())) && self.update_logo.is_none() {
            self.update_logo = Self::load_update_logo(ctx);
        }
        if self.solid.is_none() {
            self.solid = unsafe { ctx.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None) }.ok();
        }
        let solid = self.solid.as_ref().ok_or_else(|| anyhow::anyhow!("Direct2D brush unavailable"))?;
        let ctx = &DrawContext {
            device: ctx,
            dwrite: &self.dwrite,
            layouts: &self.layouts,
            scrolling: &self.scrolling,
            gradients: &self.gradients,
            solid,
        };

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

        if snap.drop_count > 0 {
            let text = snap.locale.format("drop_files", &[("count", &snap.drop_count.to_string())]);
            draw_text(ctx, &text, &self.font_small_center, D2D_RECT_F { left, top, right, bottom },
                neutral(master_alpha));
        } else if let Some(notice) = snap.notice {
            let photo = notice.is_saved_photo();
            let opacity = master_alpha * if photo {
                smoothstep(162., 208., right - left) * smoothstep(20., 34., bottom - top)
            } else { smoothstep(32., 62., bottom - top) };
            if opacity > 0.01 {
                let cy = (top + bottom) * 0.5;
                let x = left + 16.0;
                let end = right - 40.0;
                if photo {
                    self.glyph(ctx, Glyph::Camera, left + 21., cy, opacity);
                    let action = right - 36.;
                    draw_text(ctx, snap.locale.t("photo_saved_short"), &self.font_compact_title,
                        D2D_RECT_F { left: left + 36., top, right: action - 80., bottom }, neutral(opacity));
                    let over = snap.cursor_xy[0] >= left && snap.cursor_xy[0] < action
                        && (snap.cursor_xy[1] - cy).abs() < 18.;
                    fill_round_rect(ctx, action - 72., cy - 12., action, cy + 12., 12.,
                        neutral(if over { 0.22 } else { 0.12 } * opacity));
                    draw_text(ctx, snap.locale.t("photo_open"), &self.font_small_center,
                        D2D_RECT_F { left: action - 72., top, right: action, bottom }, neutral(opacity));
                } else if notice.is_pillfer_update() {
                    self.draw_update_text(ctx, snap, notice, x, cy, end, opacity);
                } else {
                    let text_x = x + 46.0;
                    fill_round_rect(ctx, x, cy - 18.0, x + 36.0, cy + 18.0, 11.0,
                        neutral(0.11 * opacity));
                    let initial = notice.app.chars().next().unwrap_or('•');
                    draw_text(ctx, initial.encode_utf8(&mut [0; 4]), &self.font_small_center,
                        D2D_RECT_F { left: x, top: cy - 18.0, right: x + 36.0, bottom: cy + 18.0 },
                        neutral(opacity));
                    draw_text(ctx, &notice.app, &self.font_small,
                        D2D_RECT_F { left: text_x, top: cy - 29.0, right: end, bottom: cy - 11.0 },
                        neutral(opacity));
                    draw_text(ctx, &notice.title, &self.font_title,
                        D2D_RECT_F { left: text_x, top: cy - 12.0, right: end, bottom: cy + 9.0 },
                        color(1.0, 1.0, 1.0, opacity));
                    draw_marquee_text(ctx, &notice.body, &self.font_compact_title,
                        D2D_RECT_F { left: text_x, top: cy + 9.0, right: end, bottom: cy + 28.0 },
                        snap.notice_elapsed, color(1.0, 1.0, 1.0, 0.78 * opacity), false);
                }
                let close_x = right - if photo { 18. } else { 22. };
                let close = HitZone { id: HitZoneId::DismissNotification(notice.id),
                    left: close_x - 15., top: cy - 15.0, right: close_x + 15., bottom: cy + 15.0 };
                let hover = close.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                if hover {
                    fill_circle(ctx, close_x, cy, 11., neutral(0.18 * opacity));
                }
                draw_close_icon(ctx, close_x, cy, 3.4, neutral(if hover { 1. } else { 0.65 } * opacity));
                if !photo || opacity >= 0.8 {
                    zones.push(HitZone { id: HitZoneId::OpenNotification(notice.id), left, top, right, bottom });
                    zones.push(close);
                }
            }
        } else if compact_a > 0.02 && snap.volume_hud_alpha > 0.05 {
            self.draw_volume_hud(ctx, snap, D2D_RECT_F { left, top, right, bottom }, compact_a);
        } else if compact_a > 0.02 && snap.suction.is_none() && let Some(toast) = snap.toast {
            // Temporarily replace compact badges as well as media. Otherwise a
            // pinned note, clock and mic can consume the entire message width.
            let cy = (top + bottom) * 0.5;
            let ink = if toast.error { color(1.,0.73,0.55,compact_a) }
                else { neutral(compact_a) };
            if !toast.error || !self.glyph(ctx,Glyph::TriangleAlert,left+17.,cy,compact_a) {
                fill_circle(ctx,left+17.,cy,3.,ink);
            }
            draw_marquee_text(ctx, &toast.label(snap.locale), &self.font_compact_title,
                D2D_RECT_F { left:left+30.,top,right:right-12.,bottom },snap.toast_elapsed,ink,false);
        } else if compact_a > 0.02 && snap.suction.is_none() {
            if snap.quick_open {
                self.draw_quick(ctx, snap, compact_a, D2D_RECT_F { left, top, right, bottom }, zones);
            }
            let bottom = if snap.quick_open { bottom.min(top + island_core::quick::HEADER_HEIGHT) } else { bottom };
            let mut content_right = if snap.shelf.is_empty() {
                right
            } else {
                let cy = (top + bottom) * 0.5;
                let x = right - 23.0;
                fill_round_rect(ctx, x - 14.0, cy - 8.0, x + 14.0, cy + 8.0, 8.0,
                    neutral(0.30 * compact_a));
                draw_text(ctx, &snap.shelf.len().to_string(), &self.font_small_center,
                    D2D_RECT_F { left: x - 12.0, top, right: x + 12.0, bottom },
                    neutral(compact_a));
                zones.push(HitZone { id: HitZoneId::ToolsSubShelf, left: x - 14.0, top, right, bottom });
                right - 38.0
            };
            let cy = (top + bottom) * 0.5;
            if snap.caffeine.is_some() {
                let cx = content_right - 16.0;
                let zone = HitZone { id: HitZoneId::Caffeine, left: content_right - 28.0, top, right: content_right, bottom };
                let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                let ink = color(1.0, 0.78, 0.40, compact_a);
                if hover { fill_circle(ctx, cx, cy, 10.0, color(1.0, 0.78, 0.40, 0.18 * compact_a)); }
                draw_stroke_round_rect(ctx, cx + 3.0, cy - 2.0, cx + 7.0, cy + 2.0, 2.0, 1.2, ink);
                fill_round_rect(ctx, cx - 6.0, cy - 3.0, cx + 4.0, cy + 4.0, 2.0, ink);
                fill_round_rect(ctx, cx - 7.0, cy + 5.0, cx + 5.0, cy + 6.0, 0.5, ink);
                for x in [cx - 3.0, cx] {
                    fill_round_rect(ctx, x, cy - 7.0, x + 1.0, cy - 4.5, 0.5, ink);
                }
                zones.push(zone);
                content_right -= 28.0;
            }
            if snap.privacy.mic_active || snap.mic_muted == Some(true) {
                let x = content_right - 46.0;
                let zone = HitZone { id: HitZoneId::MicMute(snap.mic_muted), left: x, top, right: content_right - 1.0, bottom };
                let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                let ink = match snap.mic_muted {
                    Some(true) => color(1.0, 0.37, 0.34, compact_a),
                    Some(false) => color(0.26, 0.94, 0.57, compact_a),
                    None => color(1.0, 0.72, 0.28, compact_a),
                };
                if hover { fill_round_rect(ctx, x, cy - 9.0, x + 42.0, cy + 9.0, 9.0, color(1.0, 1.0, 1.0, 0.14 * compact_a)); }
                fill_circle(ctx, x + 7.0, cy, 3.0, ink);
                let label = match snap.mic_muted { Some(true) => snap.locale.t("mic_badge_off"), Some(false) => snap.locale.t("mic_badge_on"), None => "?" };
                draw_text(ctx, label, &self.font_small_center, D2D_RECT_F { left: x + 10.0, top, right: x + 40.0, bottom }, ink);
                zones.push(zone);
                content_right = x;
            }
            if snap.stopwatch_running {
                content_right = self.draw_clock_badges(ctx, snap, compact_a, content_right, top, bottom, zones);
            }
            if let Some(reminder) = snap.notes.pinned() {
                let x = content_right - 132.0;
                fill_round_rect(ctx, x + 3.0, cy - 9.0, content_right - 6.0, cy + 9.0, 8.0,
                    neutral(0.15 * compact_a));
                draw_marquee_text(ctx, &reminder.text, &self.font_small,
                    D2D_RECT_F { left: x + 10.0, top, right: content_right - 12.0, bottom },
                    snap.time_sec, neutral(compact_a), true);
                zones.push(HitZone { id: HitZoneId::ToolsSubNotes, left: x, top, right: content_right - 1.0, bottom });
                content_right = x;
            }
            self.draw_compact_or_idle(
                factory,
                ctx,
                snap,
                &artwork_bmp,
                compact_a,
                left,
                top,
                content_right,
                bottom,
            );
        }

        if expand_a > 0.02 && !receiving && snap.notice.is_none() {
            let bloom = 0.94 + 0.06 * smoothstep(0.42, 1.0, snap.expand_t);
            let cx = (left + right) * 0.5;
            let cy = (top + bottom) * 0.5;
            let transform = Matrix3x2::scale_around(bloom, bloom, Vector2 { X: cx, Y: cy });
            let first = zones.len();
            // Hover tests run in local DIPs, while Win32 consumes stage coordinates.
            let snap = &UiSnapshot {
                cursor_xy: [
                    (snap.cursor_xy[0] - transform.M31) / bloom,
                    (snap.cursor_xy[1] - transform.M32) / bloom,
                ],
                ..*snap
            };
            unsafe { ctx.SetTransform(&transform); }
            let panel_bottom = bottom - if snap.expanded_update.is_some() { UPDATE_FOOTER_HEIGHT }
                else if snap.toast.is_some() { VOLUME_FOOTER_HEIGHT }
                else { VOLUME_FOOTER_HEIGHT * snap.volume_hud_alpha };
            self.draw_expanded(
                factory, ctx, snap, &artwork_bmp, expand_a, left, top, right, panel_bottom, zones,
            );
            // During height changes a row can still sit below the clip or
            // behind the footer. Don't expose half a slider to Tab or clicks.
            let limit = if panel_bottom < bottom { panel_bottom - 5. } else { bottom - 2. };
            zones.extract_if(first.., |zone| {
                zone.top * bloom + transform.M32 < (top + 1.).max(0.)
                    || zone.bottom * bloom + transform.M32 > bottom - 2.
                    || zone.bottom > limit
                    || zone.left * bloom + transform.M31 < left + 3.
                    || zone.right * bloom + transform.M31 > right - 3.
            }).for_each(drop);
            if let Some(notice) = snap.expanded_update {
                self.draw_expanded_update(ctx, snap, notice, D2D_RECT_F {
                    left: left + 17.0, top: panel_bottom - 5.0, right: right - 17.0, bottom: bottom - 8.0,
                }, expand_a, zones);
            } else if let Some(toast) = snap.toast {
                if toast.error { self.glyph(ctx,Glyph::TriangleAlert,left+26.,panel_bottom+8.,expand_a); }
                let ink = if toast.error { color(1., 0.72, 0.54, expand_a) }
                    else { neutral(expand_a) };
                draw_marquee_text(ctx, &toast.label(snap.locale),
                    &self.font_compact_title, D2D_RECT_F {
                        left: left + 35., top: panel_bottom - 4., right: right - 35., bottom: bottom - 6.,
                    }, snap.toast_elapsed, ink, !toast.error);
            } else if snap.volume_hud_alpha > 0.5 {
                self.draw_volume_hud(ctx, snap, D2D_RECT_F {
                    left: left + 6.0, top: panel_bottom - 5.0, right: right - 6.0, bottom: bottom - 5.0,
                }, expand_a);
            }
            if let Some(id) = snap.keyboard_focus
                && let Some(z) = zones.iter().find(|z| z.id == id)
            {
                if id == HitZoneId::CameraShutter {
                    draw_circle_stroke(ctx, (z.left + z.right)*0.5, (z.top + z.bottom)*0.5, 22., 1.6,
                        neutral(expand_a));
                } else {
                    draw_stroke_round_rect(ctx, z.left + 1., z.top + 1., z.right - 1., z.bottom - 1.,
                        7., 1.6, neutral(expand_a));
                }
            }
            unsafe {
                ctx.SetTransform(&Matrix3x2::identity());
            }
            if snap.mode != IslandMode::Expanded {
                // The closing animation can briefly show controls from the old tab.
                zones.truncate(first);
            } else if bloom < 1. {
                for zone in &mut zones[first..] {
                    zone.left = zone.left * bloom + transform.M31;
                    zone.right = zone.right * bloom + transform.M31;
                    zone.top = zone.top * bloom + transform.M32;
                    zone.bottom = zone.bottom * bloom + transform.M32;
                }
            }
            if !zones[first..].iter().any(|z| z.id == HitZoneId::NoteInput) {
                self.note_line.borrow_mut().take();
            }
        }

        unsafe {
            ctx.PopAxisAlignedClip();
        }

        if let Some(anim) = snap.suction {
            let center = [(left + right) * 0.5, (top + bottom) * 0.5];
            for i in (0..anim.cards()).rev() {
                let [x, y, scale] = anim.card(i, center);
                if scale > 0.02 {
                    let tilt = ((x - center[0]) * 0.006).clamp(-0.42, 0.42);
                    let (s, c) = tilt.sin_cos();
                    let transform = Matrix3x2 {
                        M11: c, M12: s, M21: -s, M22: c, M31: x, M32: y,
                    };
                    let alpha = master_alpha * scale.min(1.0);
                    unsafe { ctx.SetTransform(&transform); }
                    fill_round_rect(ctx, -11.0 * scale, -12.0 * scale, 11.0 * scale, 15.0 * scale,
                        4.0 * scale, color(0.0, 0.0, 0.0, 0.32 * alpha));
                    file_glyph(ctx, 0.0, 0.0, 1.65 * scale, alpha);
                    unsafe { ctx.SetTransform(&Matrix3x2::identity()); }
                }
            }
        }

        if let Some(side) = snap.edge {
            self.draw_edge_drop(ctx, snap, side, master_alpha);
        } else if l.sub_radius > 9.0 && master_alpha > 0.05 {
            self.draw_metaball_orb(ctx, snap, master_alpha);
        }

        unsafe {
            ctx.EndDraw(None, None)?;
        }
        Ok(())
    }

    fn draw_edge_drop(&self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, side: island_core::quick::Edge, alpha: f32) {
        use island_core::quick::Edge;
        let l = snap.layout;
        let half = l.sub_half_span + l.sub_radius;
        let (left, right) = (l.sub_center_x - half, l.sub_center_x + half);
        let cy = l.sub_center_y;
        let (top, bottom) = (cy - l.sub_radius, cy + l.sub_radius);
        if side == Edge::Hardware {
            let stats = snap.quick_stats;
            let ram = stats.and_then(|s| s.memory).and_then(|(used, total)| {
                (total > 0).then(|| 100. * used as f64 / total as f64)
            });
            let opacity = alpha * smoothstep(218., 241., right - left);
            let width = (right - left - 18.) / 3.;
            for (index, (key, value)) in [
                ("cpu_label", stats.and_then(|s| s.cpu)),
                ("gpu_label", stats.and_then(|s| s.gpu)),
                ("ram_label", ram),
            ].into_iter().enumerate() {
                let x = left + 9. + width * index as f32;
                let label = value.filter(|n| n.is_finite())
                    .map_or("—", |n| snap.locale.percent(n.clamp(0., 100.).round() as u8));
                draw_text(ctx, snap.locale.t(key), &self.font_small,
                    D2D_RECT_F { left: x + 6., top, right: x + width * 0.5, bottom }, neutral(0.68 * opacity));
                draw_text(ctx, label, &self.font_small_right,
                    D2D_RECT_F { left: x + width * 0.5, top, right: x + width - 6., bottom }, neutral(opacity));
            }
            return;
        }
        let a = alpha * smoothstep(60., 71., right - left);
        if a < 0.01 { return; }
        let text = if side == Edge::Brightness {
            self.glyph(ctx, Glyph::Sun, left + 16., cy, a);
            if snap.brightness_pending { "…" }
            else if !snap.brightness.supported { "—" }
            else { snap.locale.percent(snap.brightness.level.min(100)) }
        } else {
            let muted = snap.audio.master_muted;
            let level = if muted { 0. } else { snap.audio.master_volume.clamp(0., 1.) };
            draw_text(ctx, speaker_glyph(muted, level), &self.font_speaker,
                D2D_RECT_F { left: left + 6., top, right: left + 26., bottom }, neutral(a));
            snap.locale.volume_label(level)
        };
        draw_text(ctx, text, &self.font_small_right,
            D2D_RECT_F { left: left + 26., top, right: right - 10., bottom }, neutral(a));
    }

    fn draw_volume_hud(&self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, rect: D2D_RECT_F, alpha: f32) {
        let D2D_RECT_F { left, top, right, bottom } = rect;
        let a = alpha * snap.volume_hud_alpha * smoothstep(92.0, 128.0, right - left);
        if a < 0.01 { return; }
        let cy = (top + bottom) * 0.5;
        let muted = snap.audio.master_muted;
        let level = if muted { 0.0 } else { snap.audio.master_volume.clamp(0.0, 1.0) };
        let ink = neutral(a);
        draw_text(ctx, speaker_glyph(muted, level), &self.font_speaker,
            D2D_RECT_F { left: left + 9.0, top, right: left + 29.0, bottom }, ink);
        let x = left + 36.0;
        let end = right - 50.0;
        fill_round_rect(ctx, x, cy - 2.0, end, cy + 2.0, 2.0, color(1.0, 1.0, 1.0, 0.2 * a));
        if level > 0.0 {
            fill_round_rect(ctx, x, cy - 2.0, x + (end - x) * level, cy + 2.0, 2.0, ink);
        }
        draw_text(ctx, snap.locale.volume_label(level), &self.font_small_right,
            D2D_RECT_F { left: right - 49.0, top, right: right - 12.0, bottom }, ink);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_or_idle(
        &self,
        factory: &ID2D1Factory1,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        artwork: &Option<ID2D1Bitmap>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    ) {
        let cy = (top + bottom) * 0.5;

        let is_notch = snap.config.shape_mode == ShapeMode::MacBookNotch;
        let idle_pad = if is_notch { 12.0 } else { 10.0 };
        // Reserve the same location for the camera indicator across player,
        // clock and timer transitions. Never paint another badge over it.
        let start = if snap.privacy.cam_active {
            fill_circle(ctx, left + idle_pad + 3., cy, 3., color(0.18, 0.88, 0.42, alpha));
            left + idle_pad + 11.
        } else { left + idle_pad };
        let show_media = snap.media.active && snap.compact_t > 0.2;
        if show_media {
            // Apple Compact Pill / Notch: squircle artwork on left, scrolling title in center, 5 slim waveform bars on right
            let m_pad = if snap.quick_open { 16.0 } else if is_notch { 9.0 } else { 5.0 };
            let art_size = 18.0;
            let ax = if snap.privacy.cam_active { start } else { left + m_pad };
            let ay = cy - art_size * 0.5;
            if let Some(bmp) = artwork {
                draw_rounded_bitmap(factory, ctx, bmp, ax, ay, art_size, art_size, 5.0, alpha, 0.14);
            } else {
                let ink = neutral(0.92 * alpha);
                for x in [ax + 6., ax + 14.] {
                    fill_circle(ctx, x - 1.8, cy + 4., 2.4, ink);
                    fill_round_rect(ctx, x - 1., cy - 5., x + 0.6, cy + 4., 0.8, ink);
                }
                fill_round_rect(ctx, ax + 5., cy - 6., ax + 14.6, cy - 3.6, 1., ink);
            }

            let bars = 5usize;
            let bar_w = 1.8;
            let gap = 1.8;
            let total_bw = bars as f32 * bar_w + (bars - 1) as f32 * gap;
            let bx0 = right - (m_pad + 3.5) - total_bw;
            let title_right = if snap.pomodoro.running {
                let ptxt = snap.pomodoro.formatted();
                draw_text(
                    ctx,
                    &ptxt,
                    &self.font_small_right,
                    D2D_RECT_F {
                        left: bx0 - 47.0,
                        top,
                        right: bx0 - 5.0,
                        bottom,
                    },
                    neutral(0.94 * alpha),
                );
                bx0 - 51.0
            } else {
                bx0 - 7.0
            };

            let title = if snap.media.title.is_empty() {
                snap.locale.t("playing_fallback")
            } else {
                snap.media.title.as_str()
            };
            draw_marquee_text(
                ctx,
                title,
                &self.font_compact_title,
                D2D_RECT_F {
                    left: ax + art_size + 7.0,
                    top: top + 1.0,
                    right: title_right,
                    bottom: bottom - 1.0,
                },
                snap.time_sec,
                neutral(0.95 * alpha),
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
            let end = right - idle_pad;
            let agent_active = snap.agents.pending_permission.is_some() || snap.agents.has_live_activity();
            if snap.pomodoro.running || !agent_active {
                draw_text(ctx, snap.idle_time, &self.font_compact_title,
                    D2D_RECT_F { left: start, top, right: start + 35., bottom }, neutral(alpha));
            }

            if snap.pomodoro.running {
                let ptxt = snap.pomodoro.formatted();
                let digits = if snap.pomodoro.remaining_secs >= 6000 { 33. } else { 27. };
                if end - start >= 35. + digits + 19. {
                    self.glyph(ctx, Glyph::Timer, end - digits - 8., cy, 0.78 * alpha);
                }
                draw_text(
                    ctx,
                    &ptxt,
                    &self.font_small_right,
                    D2D_RECT_F {
                        left: end - digits,
                        top,
                        right: right - idle_pad,
                        bottom,
                    },
                    neutral(0.95 * alpha),
                );
            } else if agent_active {
                let lbl = if snap.agents.pending_permission.is_some() {
                    snap.locale.t("agent_request")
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
                    neutral(0.92 * alpha),
                );
            } else {
                if snap.quick_open && end - start >= 183. {
                    draw_text(ctx, snap.locale.t("quick_bar"), &self.font_small_center,
                        D2D_RECT_F { left: start + 40., top, right: end - 58., bottom },
                        color(1., 1., 1., 0.58 * alpha));
                }
                // Keep idle time and date stable as the laptop charges.
                if snap.quick_open && snap.battery.has_battery {
                    let level = snap.locale.percent(snap.battery.percent);
                    draw_text(ctx, level, &self.font_small_right,
                        D2D_RECT_F { left: end - 55., top, right: end - 26., bottom },
                        neutral(alpha));
                    draw_battery_glyph(ctx, end - 22., cy, snap.battery.percent, snap.battery.charging, alpha);
                } else {
                    draw_text(ctx, snap.idle_date, &self.font_small_right,
                        D2D_RECT_F { left: (start + end) * 0.5 + 3., top, right: end, bottom },
                        neutral(alpha));
                }
            }
        }
    }

    fn draw_metaball_orb(&self, ctx: &DrawContext<'_>, snap: &UiSnapshot<'_>, alpha: f32) {
        let l = snap.layout;
        let pulse = (snap.time_sec * 3.5).sin() * 0.5 + 0.5;
        let col = if snap.agents.pending_permission.is_some() {
            color(1.0, 0.72, 0.22, alpha)
        } else {
            neutral((0.75 + 0.25 * pulse) * alpha)
        };
        draw_circle_stroke(ctx, l.sub_center_x, l.sub_center_y, l.sub_radius * 0.42, 2.0, col);
        fill_circle(ctx, l.sub_center_x, l.sub_center_y, 2.5, col);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded(
        &self,
        factory: &ID2D1Factory1,
        ctx: &DrawContext<'_>,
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

        // Keep the artwork compact and use the surrounding padding for input.
        let tab_y0 = top + top_offset;
        let tab_y1 = tab_y0 + 18.0;
        let status = if snap.media.playing { "now_playing" }
            else if snap.media.active { "media_paused" } else { "media" };
        let tabs = [
            (ExpandedTab::Media, HitZoneId::TabMedia, snap.locale.t(status), 72.0),
            (ExpandedTab::Tools, HitZoneId::TabTools, snap.locale.t("tools"), 54.0),
            (ExpandedTab::AudioMixer, HitZoneId::TabMixer, snap.locale.t("mixer"), 63.0),
            (ExpandedTab::Agents, HitZoneId::TabAgents, snap.locale.t("agents"), 50.0),
            (ExpandedTab::System, HitZoneId::TabSystem, snap.locale.t("quick_settings"), 63.0),
        ];
        let tabs = tabs.into_iter().filter(|t| snap.config.agent_enabled || t.0 != ExpandedTab::Agents);
        let tgap = if snap.config.agent_enabled { 3.0 } else { 8.0 };
        let total_tab_w = tabs.clone().map(|t| t.3).sum::<f32>() + (tabs.clone().count() - 1) as f32 * tgap;
        let mut tx = (left + right) * 0.5 - total_tab_w * 0.5;
        for (tab_id, zone_id, label, tw) in tabs {
            let active = snap.tab == tab_id;
            let target = HitZone {
                id: zone_id, left: tx, top: tab_y0 - 3., right: tx + tw, bottom: tab_y1 + 3.,
            };
            let hovered = target.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            if active || hovered {
                let chip = HitZone { top: tab_y0 - 1., bottom: tab_y1 + 1., ..target };
                preferences::surface(ctx, chip, alpha, active, hovered);
            }
            let opacity = if active || hovered { 1. } else { 0.71 };
            let gear = tab_id == ExpandedTab::System
                && self.system_icon.get_or_init(|| TabIcon::new(ctx, include_bytes!("../assets/tool-icons/settings.svg")))
                    .as_ref().is_some_and(|icon| {
                        icon.draw(tx + (tw - ICON_SIZE) * 0.5, (tab_y0 + tab_y1 - ICON_SIZE) * 0.5, opacity * alpha)
                    });
            if !gear {
                draw_text(ctx, label, &self.font_tab,
                    D2D_RECT_F { left: tx, top: tab_y0, right: tx+tw, bottom: tab_y1 },
                    neutral(opacity * alpha));
            }
            zones.push(target);
            tx += tw + tgap;
        }

        // Whisper-quiet close X on top right (halo only on hover)
        let cx0 = right - pad - 18.0;
        let close = HitZone {
            id: HitZoneId::CollapseButton, left: cx0 - 3., top: tab_y0 - 3.,
            right: right - pad + 3., bottom: tab_y1 + 3.,
        };
        let close_hover = close.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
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
            color(1.0, 1.0, 1.0, if close_hover { 0.98 } else { 0.60 } * alpha),
        );
        zones.push(close);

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
            ExpandedTab::Tools => self.draw_tab_tools(
                factory,
                ctx,
                snap,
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
                factory,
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
        ctx: &DrawContext<'_>,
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

        let dur_ms = snap.media.duration_ms.max(1);
        let pos_ms = snap.media.current_position_ms();
        let seek_frac = if snap.media.duration_ms > 0 {
            (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        if snap.config.vinyl_artwork {
            draw_vinyl_artwork(
                factory,
                ctx,
                artwork,
                art_x + art_size * 0.5,
                art_y + art_size * 0.5,
                art_size * 0.5,
                self.vinyl_angle_deg,
                seek_frac,
                snap.media.accent_rgb,
                alpha,
            );
        } else if let Some(bmp) = artwork {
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
            snap.locale.t("media_idle")
        };
        let artist = if snap.media.active && !snap.media.artist.is_empty() {
            snap.media.artist.as_str()
        } else if snap.media.active {
            snap.media.source_app.as_str()
        } else {
            snap.locale.t("media_hint")
        };

        let title_rect = D2D_RECT_F { left: text_left, top: top + 2., right: text_right, bottom: top + 22. };
        let wave = point_in_rect(snap.cursor_xy, text_left, title_rect.top, text_right, title_rect.bottom)
            && push_wave(ctx, title_rect, snap.cursor_xy[0]);
        draw_marquee_text(
            ctx,
            title,
            &self.font_title,
            title_rect,
            snap.time_sec,
            color(1.0, 1.0, 1.0, 0.97 * alpha),
            false,
        );

        if wave { unsafe { ctx.PopLayer(); } }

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

        // Jelly Seek Bar across width below artwork
        let bar_y = top + 67.0;
        let dur = snap.media.duration_ms.max(1);
        let pos = snap.media.current_position_ms();
        let frac = if snap.media.duration_ms > 0 {
            (pos as f32 / dur as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar_left = left + 36.0;
        let bar_right = right - 36.0;
        self.draw_jelly_slider(
            ctx,
            snap,
            HitZoneId::MediaSeekBar,
            bar_left,
            bar_right,
            bar_y,
            frac,
            &fmt_ms(pos),
            alpha,
            zones,
        );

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
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        use island_core::audio_output::{OutputKind, OutputPanel};

        let outputs = snap.outputs;
        let count = outputs.devices.len();
        let feedback = outputs.feedback.as_ref().filter(|(_, end)| snap.time_sec < *end);
        let localized_feedback;
        let heading = if outputs.switching {
            snap.locale.t("audio_switching")
        } else if let Some((result, _)) = feedback {
            let (title, body) = island_core::audio_output::switch_message(snap.locale, result);
            localized_feedback = format!("{title} · {body}");
            &localized_feedback
        } else if count == 0 {
            snap.locale.t("audio_none")
        } else {
            snap.locale.t("audio_output")
        };
        let tint = match feedback {
            Some((Err(()), _)) => color(1.0, 0.62, 0.50, alpha),
            Some((Ok(_), _)) => color(0.50, 1.0, 0.78, alpha),
            None => neutral(0.78 * alpha),
        };
        draw_text(ctx, heading, &self.font_small, D2D_RECT_F {
            left, top, right, bottom: top + 15.0
        }, tint);
        let y = top + 17.0;
        let more = count > OutputPanel::PAGE_SIZE;
        let end = if more { right - 38.0 } else { right };
        let width = if count > 1 { (end - left - 5.0) * 0.5 } else { end - left };
        for (slot, device) in outputs.devices.iter().skip(outputs.first).take(OutputPanel::PAGE_SIZE).enumerate() {
            let x = left + slot as f32 * (width + 5.0);
            let zone = HitZone { id: HitZoneId::ChooseOutput(outputs.first + slot, outputs.revision()),
                left: x, top: y, right: x + width, bottom: y + 26.0 };
            let hovered = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            let selected = device.is_default;
            preferences::surface(ctx, zone, alpha, selected, hovered);
            if selected {
                fill_circle(ctx, x + 10.0, y + 13.0, 3.0, neutral(alpha));
            }
            let battery = device.battery(&snap.battery.bluetooth);
            let kind = if battery.is_some() { OutputKind::Bluetooth } else { device.kind };
            let (icon_index, svg, key): (usize, &[u8], _) = match kind {
                OutputKind::Bluetooth => (0, include_bytes!("../assets/tool-icons/bluetooth.svg"), "audio_bt"),
                OutputKind::Headphones => (1, include_bytes!("../assets/tool-icons/headphones.svg"), "audio_headphones"),
                OutputKind::Display => (2, include_bytes!("../assets/tool-icons/display.svg"), "audio_display"),
                OutputKind::Speakers => (3, include_bytes!("../assets/tool-icons/speakers.svg"), "audio_speakers"),
                OutputKind::Other => (4, include_bytes!("../assets/tool-icons/audio.svg"), "audio_device"),
            };
            let icon_x = if selected { 17. } else { 8. };
            let icon_shown = self.output_icons[icon_index]
                .get_or_init(|| TabIcon::new(ctx, svg))
                .as_ref().is_some_and(|icon| icon.draw(x + icon_x, y + 6., alpha));
            let label = snap.locale.t(key);
            let name = if hovered { &device.name } else {
                device.name.split_once('(').and_then(|(_, tail)| tail.strip_suffix(')'))
                    .filter(|part| !part.is_empty()).unwrap_or(&device.name)
            };
            let fallback;
            let text = if icon_shown || hovered || name.to_lowercase().starts_with(&label.to_lowercase()) {
                name
            } else {
                fallback = format!("{label} · {name}");
                &fallback
            };
            let inset = icon_x + if icon_shown { ICON_SIZE + 6. } else { 0. };
            let limit = zone.right - if battery.is_some() { 39.0 } else { 7.0 };
            draw_text(ctx, text, &self.font_small, D2D_RECT_F { left: x + inset,
                top: y, right: limit, bottom: zone.bottom }, color(1.0, 1.0, 1.0, 0.95 * alpha));
            if let Some(pct) = battery {
                draw_text(ctx, snap.locale.percent(pct), &self.font_small_right,
                    D2D_RECT_F { left: limit, top: y, right: zone.right - 6.0, bottom: zone.bottom },
                    color(0.60, 0.95, 0.85, alpha));
            }
            if !outputs.switching { zones.push(zone); }
        }
        if more {
            let zone = HitZone { id: HitZoneId::NextOutputs, left: end + 5.0,
                top: y, right, bottom: y + 26.0 };
            let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            fill_round_rect(ctx, zone.left, y, right, zone.bottom, 9.0,
                color(1.0, 1.0, 1.0, if hover { 0.21 } else { 0.11 } * alpha));
            draw_text(ctx, "›", &self.font_small_center,
                D2D_RECT_F { left: zone.left, top: y, right, bottom: zone.bottom },
                color(1.0, 1.0, 1.0, alpha));
            zones.push(zone);
        }
        let top = top + 50.0;
        let mute = HitZone { id: HitZoneId::MasterMute, left, top: top - 2., right: left + 95., bottom: top + 22. };
        let over = mute.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
        let muted = snap.audio.master_muted;
        preferences::surface(ctx, mute, alpha, muted, over);
        let key = match (muted, over) {
            (true, true) => "audio_unmute",
            (true, false) | (false, true) => "audio_muted",
            _ => "audio_master",
        };
        draw_text(ctx, speaker_glyph(muted, snap.audio.master_volume), &self.font_speaker,
            D2D_RECT_F { left:left+6., top:mute.top, right:left+26., bottom:mute.bottom },
            neutral(alpha));
        draw_text(ctx, snap.locale.t(key), &self.font_small_center,
            D2D_RECT_F {left:left+26., top:mute.top, right:mute.right-4., bottom:mute.bottom},
            color(1.,1.,1.,0.94*alpha));
        zones.push(mute);

        let bar_l = left + 112.0;
        let bar_r = right - 38.0;
        let bar_cy = top + 10.0;
        let m_fill = if snap.audio.master_muted {
            0.0
        } else {
            snap.audio.master_volume.clamp(0.0, 1.0)
        };
        let m_lbl = snap.locale.volume_label(snap.audio.master_volume);
        self.draw_jelly_slider(
            ctx,
            snap,
            HitZoneId::MasterVolumeBar,
            bar_l,
            bar_r,
            bar_cy,
            m_fill,
            m_lbl,
            alpha,
            zones,
        );
        draw_text(
            ctx,
            m_lbl,
            &self.font_small_right,
            D2D_RECT_F {
                left: bar_r + 4.0,
                top,
                right,
                bottom: top + 20.0,
            },
            color(1.0, 1.0, 1.0, 0.68 * alpha),
        );

        // Display Brightness slider (DDC/CI or WMI)
        let by = top + 24.0;
        let bcy = by + 10.0;
        let indent = if self.glyph(ctx,Glyph::Sun,left+10.,bcy,alpha) {22.} else {0.};
        draw_text(
            ctx,
            snap.locale.t("brightness"),
            &self.font_small,
            D2D_RECT_F {
                left: left+indent,
                top: by,
                right: bar_l - 2.,
                bottom: by + 18.0,
            },
            neutral(0.94 * alpha),
        );
        if snap.brightness.supported && !snap.brightness_pending {
            let b_frac = (snap.brightness.level as f32 / 100.0).clamp(0.0, 1.0);
            let b_lbl = snap.locale.percent(snap.brightness.level);
            self.draw_jelly_slider(ctx, snap, HitZoneId::BrightnessBar, bar_l, bar_r,
                bcy, b_frac, b_lbl, alpha, zones);
            draw_text(ctx, b_lbl, &self.font_small_right, D2D_RECT_F {
                left: bar_r + 4.0, top: by, right, bottom: by + 18.0,
            }, color(1.0, 1.0, 1.0, 0.62 * alpha));
        } else {
            let key = if snap.brightness_pending { "brightness_reading" } else { "brightness_unavailable" };
            draw_text(ctx, snap.locale.t(key), &self.font_small_right,
                D2D_RECT_F { left: left + 76., top: by, right, bottom: by + 18. },
                color(1., 1., 1., 0.62 * alpha));
        }

        let mut y = top + 48.0;
        if snap.audio.sessions.is_empty() {
            draw_text(
                ctx,
                snap.locale.t("audio_empty"),
                &self.font_sub,
                D2D_RECT_F {
                    left,
                    top: y + 6.0,
                    right,
                    bottom: y + 26.0,
                },
                color(1.0, 1.0, 1.0, 0.46 * alpha),
            );
            return;
        }
        let sessions = &snap.audio.sessions;
        let page = outputs.app_page(sessions.len());
        let pages = OutputPanel::app_pages(sessions.len());
        if pages > 1 {
            // Anchor below all three slots, including on a partial last page.
            let row = y + OutputPanel::APP_ROWS as f32 * 22. + 3.;
            let mid = (left + right) * 0.5;
            let zone = HitZone { id: HitZoneId::NextAudioApps,
                left: mid - 74., right: mid + 74., top: row, bottom: row + 25. };
            if zone.bottom <= bottom {
                let over = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                fill_round_rect(ctx, zone.left, row, zone.right, zone.bottom, 10.,
                    color(1., 1., 1., if over { 0.19 } else { 0.09 } * alpha));
                draw_text(ctx, &format!("{}  {} / {}   ›", snap.locale.t("audio_apps"), page + 1, pages),
                    &self.font_small_center, D2D_RECT_F {
                        left: zone.left, top: row, right: zone.right, bottom: zone.bottom
                    }, color(1., 1., 1., 0.9 * alpha));
                zones.push(zone);
            }
        }
        for sess in sessions.iter().skip(page * OutputPanel::APP_ROWS).take(OutputPanel::APP_ROWS) {
            let mute = HitZone {
                id: HitZoneId::AppMute(sess.pid), left, top: y - 1.,
                right: bar_l - 8., bottom: y + 19.,
            };
            if mute.contains(snap.cursor_xy[0], snap.cursor_xy[1]) {
                preferences::surface(ctx, mute, alpha, false, true);
            }
            let icon_color = if sess.muted {
                color(1., 0.79, 0.46, alpha)
            } else {
                neutral(alpha)
            };
            draw_text(ctx, speaker_glyph(sess.muted, sess.volume), &self.font_speaker,
                D2D_RECT_F { left, top: mute.top, right: left + 20., bottom: mute.bottom },
                icon_color);
            zones.push(mute);
            draw_text(
                ctx,
                &sess.name,
                &self.font_small,
                D2D_RECT_F {
                    left: left + 22.,
                    top: y,
                    right: bar_l - 8.0,
                    bottom: y + 18.0,
                },
                color(1.0, 1.0, 1.0, 0.85 * alpha),
            );
            let cy = y + 9.0;
            let v = sess.volume.clamp(0.0, 1.0);
            let a_lbl = snap.locale.volume_label(sess.volume);
            self.draw_jelly_slider(
                ctx,
                snap,
                HitZoneId::AppVolumeBar(sess.pid),
                bar_l,
                bar_r,
                cy,
                v,
                a_lbl,
                if sess.muted { alpha * 0.45 } else { alpha },
                zones,
            );
            draw_text(
                ctx,
                a_lbl,
                &self.font_small_right,
                D2D_RECT_F {
                    left: bar_r + 4.0,
                    top: y,
                    right,
                    bottom: y + 18.0,
                },
                color(1.0, 1.0, 1.0, 0.56 * alpha),
            );
            y += 22.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_jelly_slider(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        id: HitZoneId,
        left: f32,
        right: f32,
        cy: f32,
        frac: f32,
        val_label: &str,
        alpha: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let hovered = point_in_rect(snap.cursor_xy, left, cy - 9.0, right, cy + 9.0);
        let dragging = snap.active_drag_id == Some(id);
        let track_h = if dragging || hovered { 2.4 } else { 1.8 };
        fill_round_rect(
            ctx,
            left,
            cy - track_h,
            right,
            cy + track_h,
            track_h,
            color(1.0, 1.0, 1.0, 0.16 * alpha),
        );
        let clamped = frac.clamp(0.0, 1.0);
        let kx = left + (right - left) * clamped;
        if clamped > 0.005 {
            fill_round_rect(
                ctx,
                left,
                cy - track_h,
                kx,
                cy + track_h,
                track_h,
                neutral(0.92 * alpha),
            );
        }
        let (lean, bulge) = if snap.slider_motion.id == Some(id) {
            (snap.slider_motion.stretch.value, snap.slider_motion.bulge.value)
        } else { (0., 0.) };
        let rest = if hovered && !dragging { 5.2 } else { 3.8 };
        let rx = rest + (6.2 - rest) * bulge + lean.abs();
        let ry = (rest + (5.6 - rest) * bulge - lean.abs() * 0.45).max(2.6);
        {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: kx - rx,
                    top: cy - ry,
                    right: kx + rx,
                    bottom: cy + ry,
                },
                radiusX: ry,
                radiusY: ry,
            };
            let b = brush(ctx, color(1.0, 1.0, 1.0, if dragging || hovered { 0.98 } else { 0.85 } * alpha));
            unsafe { ctx.FillRoundedRectangle(&rr, b); }
        }
        if dragging || hovered {
            let bw = 38.0;
            let bx0 = (kx + lean * 2.0 - bw * 0.5).clamp(left, (right - bw).max(left));
            let by0 = cy - 23.0 - 1.5 * bulge;
            fill_round_rect(ctx, bx0, by0, bx0 + bw, by0 + 14.0, 7.0, color(0.14, 0.16, 0.22, 0.90 * alpha));
            draw_stroke_round_rect(ctx, bx0, by0, bx0 + bw, by0 + 14.0, 7.0, 0.7, color(1.0, 1.0, 1.0, 0.22 * alpha));
            draw_text(
                ctx,
                val_label,
                &self.font_small_center,
                D2D_RECT_F { left: bx0, top: by0, right: bx0 + bw, bottom: by0 + 14.0 },
                color(1.0, 1.0, 1.0, 0.98 * alpha),
            );
        }
        zones.push(HitZone {
            id,
            left,
            top: cy - 9.0,
            right,
            bottom: cy + 9.0,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_agents(
        &self,
        factory: &ID2D1Factory1,
        ctx: &DrawContext<'_>,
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
                snap.locale.t("agent_allow"),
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
                snap.locale.t("agent_deny"),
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
                snap.locale.t("agent_watching"),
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
                &snap.locale.format("agent_hook", &[("port", &snap.config.hook_port.to_string())]),
                &self.font_small,
                D2D_RECT_F {
                    left,
                    top: y + 28.0,
                    right,
                    bottom: y + 46.0,
                },
                neutral(0.62 * alpha),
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
            let status = snap.locale.t(match sess.status {
                AgentStatus::Working => "agent_working",
                AgentStatus::Waiting => "agent_waiting",
                AgentStatus::Done => "agent_done",
                AgentStatus::Error => "agent_error",
            });
            // The provider does not always know the context usage. Never
            // infer a percentage from a session's activity state.
            if let Some(pct) = sess.context_pct {
                draw_ring_arc(factory, ctx, left + 11., y + 15., 8.5, 2.,
                    f32::from(pct.min(100)) / 100., color(1., 1., 1., 0.14 * alpha), dot_col);
            }
            fill_circle(ctx, left + 11., y + 15., 3., dot_col);
            draw_text(
                ctx,
                &format!("{} · {}", sess.kind.label(), sess.workspace),
                &self.font_small,
                D2D_RECT_F {
                    left: left + 26.0,
                    top: y,
                    right: right - 100.0,
                    bottom: y + 18.0,
                },
                color(1.0, 1.0, 1.0, 0.92 * alpha),
            );
            draw_text(ctx, status, &self.font_small_right,
                D2D_RECT_F {left: right-96., top:y, right, bottom:y+18.}, dot_col);
            if let Some(pct) = sess.context_pct {
                draw_text(ctx, snap.locale.percent(pct), &self.font_small_right,
                    D2D_RECT_F {left:right-44.,top:y+16.,right,bottom:y+32.},
                    neutral(0.78 * alpha));
            }
            let action = match sess.last_action.as_str() {
                "updated" | "activity" => "",
                name => name,
            };
            draw_text(ctx, action, &self.font_small,
                D2D_RECT_F {left:left+26.,top:y+16.,right:right-48.,bottom:y+32.},
                color(1.,1.,1.,0.70*alpha));
            y += 36.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_tools(
        &self,
        factory: &ID2D1Factory1,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let items = [
            (Some(ToolsSubTab::Shelf), HitZoneId::ToolsSubShelf, "shelf"),
            (Some(ToolsSubTab::Clips), HitZoneId::ToolsSubClips, "clips"),
            (Some(ToolsSubTab::Notes), HitZoneId::ToolsSubNotes, "notes"),
            (Some(ToolsSubTab::Focus), HitZoneId::ToolsSubFocus, "focus"),
            (Some(ToolsSubTab::Camera), HitZoneId::ToolsCamera, "camera"),
            (None, HitZoneId::TriggerOcr, "ocr"),
        ];
        let icons: [&[u8]; 6] = [
            include_bytes!("../assets/tool-icons/inbox.svg"),
            include_bytes!("../assets/tool-icons/clipboard.svg"),
            include_bytes!("../assets/tool-icons/sticky-note.svg"),
            include_bytes!("../assets/tool-icons/timer.svg"),
            include_bytes!("../assets/tool-icons/camera.svg"),
            include_bytes!("../assets/tool-icons/scan-text.svg"),
        ];
        let row_bottom = top + 21.0;
        fill_round_rect(ctx, left, top-1.0, right, row_bottom+1.0, 11.5,
            color(1.,1.,1.,0.055*alpha));
        let segment_width = (right - left - 4.) / 6.;
        for (index, (tab, id, key)) in items.into_iter().enumerate() {
            let x0 = left + 2. + index as f32 * segment_width;
            let x1 = left + 2. + (index + 1) as f32 * segment_width;
            let zone = HitZone { id, left: x0, top: top - 1.5, right: x1, bottom: row_bottom + 1.5 };
            let active = tab == Some(snap.tools_sub);
            let hovered = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            let opacity = if active || hovered { 0.98 } else { 0.72 } * alpha;
            if active || hovered {
                preferences::surface(ctx, HitZone {left:x0+1.,top:top+1.,right:x1-1.,bottom:row_bottom-1.,..zone},alpha,active,hovered);
            }
            let show_icon = !hovered && snap.keyboard_focus != Some(id) && self.tool_icons[index].get_or_init(|| TabIcon::new(ctx, icons[index]))
                .as_ref().is_some_and(|icon| icon.draw((x0+x1-ICON_SIZE)*0.5,(top+row_bottom-ICON_SIZE)*0.5,opacity));
            if !show_icon {
                draw_text(ctx, snap.locale.t(key), &self.font_small_center,
                    D2D_RECT_F { left: x0, top, right: x1, bottom: row_bottom },
                    color(1.0, 1.0, 1.0, opacity));
            }
            zones.push(zone);
        }

        let body_t = top + 25.0;
        if let Some(qr) = snap.qr {
            let size = (bottom - body_t - 6.).clamp(0., 186.);
            if size < 120. { return; }
            let mut cache = self.qr_cache.borrow_mut();
            if cache.as_ref().is_none_or(|(bits, _)| *bits != qr.dark) {
                let side = qr.width + 8;
                let mut rgba = vec![255u8; side * side * 4];
                for (i, &dark) in qr.dark.iter().enumerate() {
                    if dark {
                        let offset = ((i / qr.width + 4) * side + i % qr.width + 4) * 4;
                        rgba[offset..offset + 3].fill(0);
                    }
                }
                *cache = Self::bitmap(ctx, &rgba, side as u32, side as u32).map(|bmp| (qr.dark.clone(), bmp));
            }
            let cy = (body_t + bottom) * 0.5;
            let rect = D2D_RECT_F { left, right: left + size, top: cy - size * 0.5, bottom: cy + size * 0.5 };
            if let Some((_, bitmap)) = cache.as_ref() {
                use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
                unsafe { ctx.DrawBitmap(bitmap, Some(&rect), alpha, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) };
            }
            let x = rect.right + 10.;
            let label = |text: &str, y: f32| draw_text(ctx, text, &self.font_small_center,
                D2D_RECT_F { left: x, top: y, right, bottom: y + 19. }, color(1., 1., 1., alpha));
            if qr.file {
                label(&qr.label, cy - 48.);
                label(snap.locale.t("qr_wifi"), cy - 24.);
                label(snap.locale.t("qr_expiry"), cy - 6.);
            } else {
                label(snap.locale.t("qr_scan"), cy - 20.);
            }
            fill_round_rect(ctx, x, cy + 25., right, cy + 50., 9., color(1., 1., 1., 0.14 * alpha));
            label(snap.locale.t("qr_close"), cy + 28.);
            zones.push(HitZone { id: HitZoneId::CloseQr, left: x, right, top: cy + 25., bottom: cy + 50. });
            return;
        }
        let pages = ToolPage::count(match snap.tools_sub {
            ToolsSubTab::Notes => snap.notes.rows.len(),
            ToolsSubTab::Shelf => snap.shelf.len(),
            ToolsSubTab::Clips => snap.clips.len(),
            _ => 0,
        });
        let feedback = snap.copy_feedback.filter(|_| {
            matches!(snap.tools_sub, ToolsSubTab::Shelf | ToolsSubTab::Clips | ToolsSubTab::Notes)
        });
        let mid = (left + right) * 0.5;
        let y = bottom - 20.0;
        let page = snap.tool_page.index();
        let export_status = snap.export_feedback.filter(|_| snap.tools_sub == ToolsSubTab::Shelf);
        if let Some(key) = export_status {
            draw_text(ctx, snap.locale.t(key), &self.font_small_center,
                D2D_RECT_F { left: left + 60., top: y, right: right - 113., bottom: y + 20. },
                color(1., 1., 1., alpha));
        } else if let Some(ok) = feedback {
            draw_text(ctx, snap.locale.t(if ok { "copied" } else { "copy_error" }),
                &self.font_small_center,
                D2D_RECT_F { left: mid - 32.0, top: y, right: mid + 32.0, bottom: y + 20.0 },
                if ok { color(0.48, 1.0, 0.78, alpha) } else { color(1.0, 0.60, 0.50, alpha) });
        } else if pages > 1 {
            draw_text(ctx, &format!("{} / {}", page + 1, pages), &self.font_small_center,
                D2D_RECT_F { left: mid - 32.0, top: y, right: mid + 32.0, bottom: y + 20.0 },
                color(1.0, 1.0, 1.0, 0.80 * alpha));
        }
        if pages > 1 && export_status.is_none() {
            for (delta, label, x, enabled) in [
                (-1, "‹", mid - 65.0, page > 0),
                (1, "›", mid + 33.0, page + 1 < pages),
            ] {
                let zone = HitZone { id: HitZoneId::ToolsPage(delta), left: x, top: y, right: x + 32.0, bottom: y + 20.0 };
                let hover = enabled && zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                fill_round_rect(ctx, x, y, zone.right, zone.bottom, 8.0,
                    color(1.0, 1.0, 1.0, if hover { 0.22 } else { 0.08 } * alpha));
                draw_text(ctx, label, &self.font_small_center,
                    D2D_RECT_F { left: x, top: y, right: zone.right, bottom: zone.bottom },
                    color(1.0, 1.0, 1.0, if enabled { 0.96 } else { 0.32 } * alpha));
                if enabled {
                    zones.push(zone);
                }
            }
        }
        match snap.tools_sub {
            ToolsSubTab::Camera => self.draw_camera(factory, ctx, snap, alpha,
                D2D_RECT_F { left, top: body_t + 3.0, right, bottom }, zones),
            ToolsSubTab::Notes => self.draw_notes(ctx, snap, alpha, left, body_t, right, bottom, zones),
            ToolsSubTab::Shelf => {
                if snap.shelf.is_empty() {
                    draw_stroke_round_rect(
                        ctx,
                        left,
                        body_t,
                        right,
                        bottom - 4.0,
                        10.0,
                        1.0,
                        color(1.0, 1.0, 1.0, 0.16 * alpha),
                    );
                    draw_text(
                        ctx,
                        snap.locale.t("shelf_empty"),
                        &self.font_small_center,
                        D2D_RECT_F { left, top: body_t + 10.0, right, bottom: body_t + 30.0 },
                        color(1.0, 1.0, 1.0, 0.58 * alpha),
                    );
                    let add_w = 104.0;
                    let ax0 = (left + right) * 0.5 - add_w * 0.5;
                    let ah = point_in_rect(snap.cursor_xy, ax0, body_t + 36.0, ax0 + add_w, body_t + 60.0);
                    fill_round_rect(
                        ctx,
                        ax0,
                        body_t + 36.0,
                        ax0 + add_w,
                        body_t + 60.0,
                        10.0,
                        color(1.0, 1.0, 1.0, if ah { 0.22 } else { 0.13 } * alpha),
                    );
                    self.caption(ctx,Glyph::FilePlus2,snap.locale.t("add_file").trim_start_matches("+ "),
                        D2D_RECT_F { left: ax0, top: body_t + 36.0, right: ax0 + add_w, bottom: body_t + 60.0 },alpha);
                    zones.push(HitZone { id: HitZoneId::ShelfAddFile, left: ax0, top: body_t + 36.0, right: ax0 + add_w, bottom: body_t + 60.0 });
                } else {
                    let mut y = body_t;
                    for item in snap.shelf.iter().skip(snap.tool_page.offset()).take(ToolPage::ROWS) {
                        let row = HitZone { id: HitZoneId::ShelfRow(item.id), left, top: y, right: right - 112.0, bottom: y + 22.0 };
                        let selected = snap.selected_files.contains(&item.id);
                        let hover = row.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                        fill_round_rect(ctx, left, y, right, y + 22.0, 7.0,
                            if selected { neutral(0.33 * alpha) }
                            else { color(1.0, 1.0, 1.0, if hover { 0.14 } else { 0.07 } * alpha) });
                        file_glyph(ctx, left + 12.0, y + 11.0, 0.85, alpha);
                        zones.push(row);
                        let sz = if item.size_bytes >= 1_048_576 {
                            format!("{:.1} MB", item.size_bytes as f64 / 1_048_576.0)
                        } else {
                            format!("{} KB", (item.size_bytes / 1024).max(1))
                        };
                        draw_text(
                            ctx,
                            &format!("{}  ({})", item.display_path(snap.shelf), sz),
                            &self.font_small,
                            D2D_RECT_F { left: left + 24.0, top: y, right: right - 114.0, bottom: y + 22.0 },
                            color(1.0, 1.0, 1.0, 0.90 * alpha),
                        );
                        let btns = [
                            (HitZoneId::ShelfCopyFile(item.id), snap.locale.t("copy"), right - 108.0, right - 68.0),
                            (HitZoneId::ShelfOpen(item.id), snap.locale.t("open"), right - 64.0, right - 24.0),
                            (HitZoneId::ShelfRemove(item.id), "x", right - 20.0, right - 2.0),
                        ];
                        for (id, bl, x0, x1) in btns {
                            let bh = point_in_rect(snap.cursor_xy, x0, y + 2.0, x1, y + 20.0);
                            fill_round_rect(ctx, x0, y + 2.0, x1, y + 20.0, 5.0, color(1.0, 1.0, 1.0, if bh { 0.22 } else { 0.11 } * alpha));
                            let zone = HitZone {id,left:x0,top:y+2.,right:x1,bottom:y+20.};
                            match id {
                                HitZoneId::ShelfCopyFile(_) => self.action(ctx,snap,zone,Glyph::Copy,bl,alpha),
                                HitZoneId::ShelfOpen(_) => self.action(ctx,snap,zone,Glyph::ExternalLink,bl,alpha),
                                _ => draw_close_icon(ctx,(x0+x1)*0.5,y+11.,3.,color(1.,1.,1.,alpha)),
                            }
                            zones.push(HitZone { id, left: x0, top: y + 2.0, right: x1, bottom: y + 20.0 });
                        }
                        y += 23.0;
                    }
                    let fy = bottom - 20.0;
                    let actions_y = fy - 23.0;
                    let step = (right - left) / 3.0;
                    let selected = snap.selected_files.len();
                    let image_selected = island_core::shelf::selected_image(snap.shelf, snap.selected_files).is_some();
                    use island_core::shelf::ImageAction;
                    let image_step = (right - left) / 4.;
                    let image_actions = [
                        (ImageAction::Png, "PNG"),
                        (ImageAction::Jpeg, "JPG 82%"),
                        (ImageAction::WebP, "WebP"),
                        (ImageAction::HalfSize, snap.locale.t("image_half")),
                    ].into_iter().enumerate().filter(|_| image_selected).map(|(index, (action, label))| {
                        let x = left + index as f32 * image_step;
                        (HitZoneId::ShelfImage(action), label, x, x + image_step - 3., actions_y - 23., !snap.image_busy)
                    });
                    for (id, label, x0, x1, y, enabled) in [
                        (HitZoneId::ShelfCopyPaths, snap.locale.t("shelf_copy_paths"), left, left + step - 3.0, actions_y, selected != 0),
                        (HitZoneId::ShelfOpenFolder, snap.locale.t("shelf_open_folder"), left + step, left + 2.0 * step - 3.0, actions_y, selected == 1),
                        (HitZoneId::ShelfZip, snap.locale.t(if snap.shelf_zip_busy { "shelf_zipping" } else { "shelf_zip" }), left + 2.0 * step, right - 44., actions_y, selected != 0 && !snap.shelf_zip_busy),
                        (HitZoneId::ShelfQr, "QR", right - 41., right, actions_y, selected == 1),
                        (HitZoneId::ShelfAddFile, snap.locale.t("add"), left, left + 58.0, fy, true),
                        (HitZoneId::ShelfRemember, snap.locale.t(if snap.config.remember_shelf { "saved_shelf" } else { "remember_shelf" }), right - 111.0, right - 54.0, fy, true),
                        (HitZoneId::ShelfClear, snap.locale.t("clear"), right - 50.0, right, fy, true),
                    ].into_iter().chain(image_actions) {
                        if !enabled && !matches!(id, HitZoneId::ShelfImage(_) | HitZoneId::ShelfZip if snap.shelf_zip_busy || snap.image_busy) { continue; }
                        let bh = enabled && point_in_rect(snap.cursor_xy, x0, y, x1, y + 18.0);
                        let bg_alpha = if bh { 0.20 } else if enabled { 0.10 } else { 0.04 };
                        let text_alpha = if enabled { 0.88 } else { 0.38 };
                        fill_round_rect(ctx, x0, y, x1, y + 18.0, 7.0, color(1.0, 1.0, 1.0, bg_alpha * alpha));
                        draw_text(ctx, label, &self.font_small_center, D2D_RECT_F { left: x0, top: y, right: x1, bottom: y + 18.0 }, color(1.0, 1.0, 1.0, text_alpha * alpha));
                        if enabled {
                            zones.push(HitZone { id, left: x0, top: y, right: x1, bottom: y + 18.0 });
                        }
                    }
                }
            }
            ToolsSubTab::Clips => {
                if snap.clips.is_empty() {
                    draw_text(
                        ctx,
                        snap.locale.t("clips_empty"),
                        &self.font_sub,
                        D2D_RECT_F { left, top: body_t + 20.0, right, bottom: body_t + 44.0 },
                        color(1.0, 1.0, 1.0, 0.52 * alpha),
                    );
                } else {
                    let mut y = body_t;
                    for clip in snap.clips.iter().skip(snap.tool_page.offset()).take(ToolPage::ROWS) {
                        let ch = point_in_rect(snap.cursor_xy, left, y, right, y + 20.0);
                        fill_round_rect(ctx, left, y, right, y + 20.0, 6.0, color(1.0, 1.0, 1.0, if ch { 0.17 } else { 0.08 } * alpha));
                        let mut label_left = left + 8.0;
                        if let Some(image) = &clip.image {
                            let bitmap = thumbnail(&mut self.thumbnails.borrow_mut(), clip.id, || {
                                Self::bitmap(ctx, &image.thumbnail, image.width, image.height)
                            });
                            if let Some(bmp) = bitmap.as_ref() {
                                let scale = 16.0 / image.width.max(image.height) as f32;
                                let w = image.width as f32 * scale;
                                let h = image.height as f32 * scale;
                                draw_rounded_bitmap(factory, ctx, bmp, left + 14.0 - w * 0.5,
                                    y + 10.0 - h * 0.5, w, h, 3.0_f32.min(w.min(h) * 0.5), alpha, 0.14);
                                label_left = left + 28.0;
                            }
                        }
                        let text_end = if clip.image.is_none() {
                            if point_in_rect(snap.cursor_xy,right-81.,y,right-45.,y+20.) || !self.glyph(ctx,Glyph::QrCode,right-63.,y+10.,alpha) { draw_text(ctx, "QR", &self.font_small_center,
                                D2D_RECT_F { left: right - 80., top: y, right: right - 46., bottom: y + 20. },
                                neutral(alpha)); }
                            right - 82.
                        } else { right - 44. };
                        draw_text(
                            ctx,
                            &clip.preview,
                            &self.font_small,
                            D2D_RECT_F { left: label_left, top: y, right: text_end, bottom: y + 20.0 },
                            color(1.0, 1.0, 1.0, 0.90 * alpha),
                        );
                        if ch || !self.glyph(ctx,Glyph::Copy,right-24.,y+10.,alpha) { draw_text(
                            ctx,
                            snap.locale.t("copy"),
                            &self.font_small_right,
                            D2D_RECT_F { left: right - 42.0, top: y, right: right - 8.0, bottom: y + 20.0 },
                            neutral(0.72 * alpha),
                        ); }
                        zones.push(HitZone { id: HitZoneId::ClipCopy(clip.id), left, top: y, right, bottom: y + 20.0 });
                        if clip.image.is_none() {
                            zones.push(HitZone { id: HitZoneId::ClipQr(clip.id), left: right - 81., top: y, right: right - 45., bottom: y + 20. });
                        }
                        y += 22.0;
                    }
                }
            }
            ToolsSubTab::Focus => {
                draw_text(
                    ctx,
                    &snap.pomodoro.formatted(),
                    &self.font_timer,
                    D2D_RECT_F { left, top: body_t, right: left + 120.0, bottom: body_t + 36.0 },
                    color(1.0, 1.0, 1.0, 0.96 * alpha),
                );
                let tog_lbl = if snap.pomodoro.running { snap.locale.t("pause") } else { snap.locale.t("start") };
                let bx0 = right - 124.0;
                for (id, bl, x0, x1) in [
                    (HitZoneId::PomodoroToggle, tog_lbl, bx0, bx0 + 58.0),
                    (HitZoneId::PomodoroReset, snap.locale.t("reset"), bx0 + 64.0, right),
                ] {
                    let bh = point_in_rect(snap.cursor_xy, x0, body_t + 6.0, x1, body_t + 28.0);
                    fill_round_rect(ctx, x0, body_t + 6.0, x1, body_t + 28.0, 8.0, color(1.0, 1.0, 1.0, if bh { 0.22 } else { 0.12 } * alpha));
                    let icon = if id == HitZoneId::PomodoroReset { Glyph::RotateCcw }
                        else if snap.pomodoro.running { Glyph::Pause } else { Glyph::Play };
                    self.action(ctx,snap,HitZone {id,left:x0,top:body_t+6.,right:x1,bottom:body_t+28.},icon,bl,alpha);
                    zones.push(HitZone { id, left: x0, top: body_t + 6.0, right: x1, bottom: body_t + 28.0 });
                }
                let py = body_t + 44.0;
                fill_round_rect(ctx, left, py, right, py + 4.0, 2.0, color(1.0, 1.0, 1.0, 0.15 * alpha));
                let pf = snap.pomodoro.progress();
                if pf > 0.005 {
                    fill_round_rect(ctx, left, py, left + (right - left) * pf, py + 4.0, 2.0, neutral(0.92 * alpha));
                }
                let cy = body_t + 58.0;
                let mut px = left;
                for &(mins, ref label) in snap.locale.focus_presets() {
                    let act = snap.pomodoro.total_secs == mins * 60;
                    let ph = point_in_rect(snap.cursor_xy, px, cy, px + 54.0, cy + 22.0);
                    fill_round_rect(ctx, px, cy, px + 54.0, cy + 22.0, 8.0, color(1.0, 1.0, 1.0, if act { 0.22 } else if ph { 0.14 } else { 0.08 } * alpha));
                    draw_text(ctx, label, &self.font_small_center, D2D_RECT_F { left: px, top: cy, right: px + 54.0, bottom: cy + 22.0 }, color(1.0, 1.0, 1.0, 0.92 * alpha));
                    zones.push(HitZone { id: HitZoneId::PomodoroPreset(mins), left: px, top: cy, right: px + 54.0, bottom: cy + 22.0 });
                    px += 60.0;
                }
                for (delta, label, x0, x1) in [(-1, "−", right - 70.0, right - 38.0), (1, "+", right - 32.0, right)] {
                    let enabled = snap.pomodoro.adjusted_minutes(delta).is_some();
                    let zone = HitZone { id: HitZoneId::PomodoroAdjust(delta), left: x0, top: cy, right: x1, bottom: cy + 22.0 };
                    let hover = enabled && zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                    fill_round_rect(ctx, x0, cy, x1, cy + 22.0, 8.0,
                        color(1.0, 1.0, 1.0, if hover { 0.22 } else { 0.10 } * alpha));
                    draw_text(ctx, label, &self.font_small_center,
                        D2D_RECT_F { left: x0, top: cy, right: x1, bottom: cy + 22.0 },
                        color(1.0, 1.0, 1.0, if enabled { 0.94 } else { 0.35 } * alpha));
                    if enabled { zones.push(zone); }
                }
                self.draw_stopwatch(ctx, snap, alpha, left, body_t + 87.0, right, zones);
            }
            ToolsSubTab::Palette => {
                self.draw_editor(ctx, snap, alpha, left, body_t, right, zones);
                let mut y = body_t + 26.0;
                for (idx, item) in snap.palette.results.iter().enumerate().skip(snap.palette.selected.saturating_sub(2)).take(3) {
                    let sel = idx == snap.palette.selected;
                    let rh = point_in_rect(snap.cursor_xy, left, y, right, y + 20.0);
                    fill_round_rect(
                        ctx,
                        left,
                        y,
                        right,
                        y + 20.0,
                        6.0,
                        color(1.0, 1.0, 1.0, if sel { 0.20 } else if rh { 0.13 } else { 0.06 } * alpha),
                    );
                    let indent = if self.glyph(ctx,actions::command(&item.action),left+14.,y+10.,0.85*alpha) {20.} else {0.};
                    draw_text(
                        ctx,
                        &item.title,
                        &self.font_small,
                        D2D_RECT_F { left: left + 8.0 + indent, top: y, right: right - 120.0, bottom: y + 20.0 },
                        color(1.0, 1.0, 1.0, 0.94 * alpha),
                    );
                    draw_text(
                        ctx,
                        if !snap.config.ocr_unavailable && matches!(item.action,
                            island_core::PaletteAction::Builtin(island_core::BuiltinCmd::TriggerOcr)) {
                            snap.config.ocr_keys()
                        } else {
                            &item.subtitle
                        },
                        &self.font_small_right,
                        D2D_RECT_F { left: right - 120.0, top: y, right: right - 8.0, bottom: y + 20.0 },
                        color(1.0, 1.0, 1.0, 0.50 * alpha),
                    );
                    zones.push(HitZone { id: HitZoneId::PaletteItem(idx), left, top: y, right, bottom: y + 20.0 });
                    y += 22.0;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_system(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        _bottom: f32,
        zones: &mut Vec<HitZone>,
    ) {
        if snap.settings == SettingsPage::Pins {
            self.draw_quick_editor(ctx, snap, alpha, left, top, right, zones);
            return;
        }
        if snap.settings != SettingsPage::Home {
            self.preferences(ctx, snap, alpha, D2D_RECT_F { left, top, right, bottom: _bottom }, zones);
            return;
        }
        if let Some(stats) = snap.hardware {
            self.draw_hardware(ctx, snap, stats, alpha, left, top, right, zones);
            return;
        }
        let top = if let Some((temperature, code)) = snap.weather {
            let key = match code {
                0 => "weather_clear",
                1..=3 => "weather_cloud",
                45 | 48 => "weather_fog",
                51..=67 | 80..=82 => "weather_rain",
                71..=77 | 85 | 86 => "weather_snow",
                95..=99 => "weather_storm",
                _ => "weather",
            };
            let summary = format!("{temperature} °C   ·   {}   ·   Open-Meteo", snap.locale.t(key));
            draw_text(ctx, &summary, &self.font_small,
                D2D_RECT_F { left, top, right, bottom: top + 18. }, neutral(alpha));
            top + 19.
        } else { top };
        let t = |key: &'static str| snap.locale.t(key);
        let mut bat_str = if snap.battery.has_battery {
            let status = if snap.battery.charging { t("charging") }
                else if snap.battery.on_ac { t("mains") } else { t("discharging") };
            format!("{} {} ({status})", t("battery"), snap.locale.percent(snap.battery.percent))
        } else {
            t("power").to_owned()
        };
        for (i, device) in snap.battery.bluetooth.iter().take(2).enumerate() {
            use std::fmt::Write;
            bat_str.push_str(" · ");
            if i == 0 {
                bat_str.push_str(t("bluetooth_label"));
                bat_str.push(' ');
            }
            let _ = write!(bat_str, "{} {}", device.name, snap.locale.percent(device.percent));
        }
        draw_text(ctx, &bat_str, &self.font_small,
            D2D_RECT_F { left: left + 4., top, right: right - 4., bottom: top + 17. },
            neutral(0.96 * alpha));
        // A long microphone client must never push camera access off the panel.
        let middle = (left + right) * 0.5;
        for (device, client, active, x, end) in [
            ("mic", snap.privacy.mic_app.as_deref(), snap.privacy.mic_active, left + 4., middle - 4.),
            ("camera", snap.privacy.cam_app.as_deref(), snap.privacy.cam_active, middle + 4., right - 4.),
        ] {
            let label = match client {
                Some(name) => format!("{} · {name}", t(device)),
                None => format!("{} {}", t(device), t(if active { "privacy_in_use" } else { "privacy_idle" })),
            };
            draw_text(ctx, &label, &self.font_small,
                D2D_RECT_F { left: x, top: top + 17., right: end, bottom: top + 34. },
                neutral(0.73 * alpha));
        }
        let quick_top = top + 40.0;
        let quick_bottom = quick_top + 27.0;
        let on = snap.caffeine.is_some();
        let mic_key = match (snap.mic_muted, on) {
            (Some(true), true) => "mic_muted_short",
            (Some(false), true) => "mic_on_short",
            (None, true) => "mic_error_short",
            (Some(true), false) => "mic_muted",
            (Some(false), false) => "mic_on",
            (None, false) => "mic_error",
        };
        let awake = awake_label(snap.locale, on, snap.awake_seconds);
        let w = right - left;
        let split = left + if on { 86. } else { (w - 4.) * 0.5 };
        let mut x = left;
        for (id, label, end, selected) in [
            (HitZoneId::MicMute(snap.mic_muted), t(mic_key), split, snap.mic_muted == Some(true)),
            (HitZoneId::Caffeine, awake.as_str(), if on { right - 144. } else { right }, on),
            (HitZoneId::CaffeineDuration(30), t("awake_30"), right - 96., snap.caffeine == Some(30)),
            (HitZoneId::CaffeineDuration(60), t("awake_60"), right - 48., snap.caffeine == Some(60)),
            (HitZoneId::CaffeineDuration(120), t("awake_120"), right, snap.caffeine == Some(120)),
        ] {
            if !on && matches!(id, HitZoneId::CaffeineDuration(_)) { break; }
            let zone = HitZone { id, left: x, top: quick_top, right: end, bottom: quick_bottom };
            preferences::surface(ctx, zone, alpha, selected, zone.contains(snap.cursor_xy[0],snap.cursor_xy[1]));
            let rect = D2D_RECT_F {left:x,top:quick_top,right:end,bottom:quick_bottom};
            match id {
                HitZoneId::MicMute(muted) => self.caption(ctx,if muted==Some(true) {Glyph::MicOff} else {Glyph::Mic},label,rect,alpha),
                HitZoneId::Caffeine => self.caption(ctx,Glyph::Coffee,label,rect,alpha),
                _ => draw_text(ctx,label,&self.font_small_center,rect,color(1.,1.,1.,alpha)),
            }
            zones.push(zone);
            x = end + 4.;
        }
        self.preferences(ctx, snap, alpha, D2D_RECT_F {left,top:top+75.,right,bottom:_bottom}, zones);
        let update_top = top + 164.;
        let update_bottom = update_top + 26.;
        let hardware = HitZone { id: HitZoneId::Hardware, left, top: update_top, right:left+w*0.42, bottom:update_bottom };
        preferences::surface(ctx, hardware, alpha, false, hardware.contains(snap.cursor_xy[0],snap.cursor_xy[1]));
        self.caption(ctx,Glyph::Cpu,t("hardware"),
            D2D_RECT_F {left, top:update_top,right:hardware.right,bottom:update_bottom},alpha);
        zones.push(hardware);
        let row_left = left;
        let left = hardware.right + 6.;
        let zone = HitZone {
            id: HitZoneId::CheckUpdates,
            left,
            top: update_top,
            right,
            bottom: update_bottom,
        };
        let label = if let Some(percent) = snap.download_percent {
            if percent == 100 {
                t("update_verifying").to_owned()
            } else {
                format!("{} {}", t("update_downloading"), snap.locale.percent(percent))
            }
        } else if let Some(version) = snap.update_version {
            format!("{} · {version}", t("update_install_short"))
        } else {
            t("tray_check_updates").to_owned()
        };
        let hover = snap.download_percent.is_none() && zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
        let update_bg = if snap.update_version.is_some() && snap.download_percent.is_none() {
            neutral(if hover { 0.27 } else { 0.16 } * alpha)
        } else {
            color(1.0, 1.0, 1.0, if hover { 0.20 } else { 0.11 } * alpha)
        };
        fill_round_rect(ctx, left, update_top, right, update_bottom, 10.0, update_bg);
        if let Some(percent) = snap.download_percent.filter(|p| *p > 0) {
            let progress_right = left + (right - left) * f32::from(percent) / 100.0;
            fill_round_rect(ctx, left, update_top, progress_right, update_bottom, 10.0,
                color(1.0, 1.0, 1.0, 0.12 * alpha));
        }
        self.caption(ctx,Glyph::RefreshCw,&label,D2D_RECT_F {left,top:update_top,right,bottom:update_bottom},alpha);
        if snap.download_percent.is_none() {
            zones.push(zone);
        }

        if snap.download_percent.is_none() && snap.update_version.is_some() {
            let left = row_left;
            let top = update_bottom + 6.0;
            let bottom = top + 25.0;
            let middle = (left + right) * 0.5;
            for (id, text, x0, x1) in [
                (HitZoneId::DeferUpdate, t("update_later"), left, middle - 3.0),
                (HitZoneId::SkipUpdate, t("update_skip"), middle + 3.0, right),
            ] {
                let zone = HitZone { id, left: x0, top, right: x1, bottom };
                let hover = zone.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
                fill_round_rect(ctx, x0, top, x1, bottom, 10.0,
                    color(1.0, 1.0, 1.0, if hover { 0.20 } else { 0.11 } * alpha));
                draw_text(ctx, text, &self.font_small_center,
                    D2D_RECT_F { left: x0, top, right: x1, bottom },
                    color(1.0, 1.0, 1.0, 0.94 * alpha));
                zones.push(zone);
            }
        }
    }
}

fn speaker_glyph(muted: bool, level: f32) -> &'static str {
    if muted { "\u{e74f}" }
            else if level == 0.0 { "\u{e992}" }
            else if level <= 0.33 { "\u{e993}" }
            else if level <= 0.66 { "\u{e994}" }
            else { "\u{e995}" }
}

fn luminous_wave_color(rgb: [f32; 3], alpha: f32) -> D2D1_COLOR_F {
    let r = (rgb[0] * 0.35 + 0.65).clamp(0.76, 1.0);
    let g = (rgb[1] * 0.35 + 0.65).clamp(0.76, 1.0);
    let b = (rgb[2] * 0.35 + 0.65).clamp(0.76, 1.0);
    color(r, g, b, alpha)
}

fn file_glyph(ctx: &DrawContext<'_>, x: f32, y: f32, s: f32, a: f32) {
    fill_round_rect(ctx, x - 6.0*s, y - 8.0*s, x + 6.0*s, y + 8.0*s, 2.0*s,
        neutral(a));
    for (dy, w) in [(-3.0, 3.0), (0.0, 3.0), (3.0, 1.0)] {
        fill_round_rect(ctx, x - 3.0*s, y + dy*s, x + w*s, y + (dy + 1.2)*s, 0.5*s,
            color(0.12, 0.33, 0.55, a));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_bitmap(
    factory: &ID2D1Factory1,
    ctx: &DrawContext<'_>,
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
        let mut params = D2D1_LAYER_PARAMETERS1 {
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
            ManuallyDrop::drop(&mut params.geometricMask);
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
    ctx: &DrawContext<'_>,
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
    let b = brush(ctx, c);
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
        ctx.FillGeometry(&path, b, None);
    }
}

fn draw_pause_icon(ctx: &DrawContext<'_>, cx: f32, cy: f32, c: D2D1_COLOR_F) {
    fill_round_rect(ctx, cx - 5.2, cy - 6.0, cx - 1.5, cy + 6.0, 1.2, c);
    fill_round_rect(ctx, cx + 1.5, cy - 6.0, cx + 5.2, cy + 6.0, 1.2, c);
}

fn draw_skip_icon(
    factory: &ID2D1Factory1,
    ctx: &DrawContext<'_>,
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
    let b = brush(ctx, c);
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
        ctx.FillGeometry(&path, b, None);
    }
    let bar_x = if next { cx + 3.0 } else { cx - 5.0 };
    fill_round_rect(ctx, bar_x, cy - 4.6, bar_x + 2.0, cy + 4.6, 0.9, c);
}

fn draw_close_icon(ctx: &DrawContext<'_>, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
    let b = brush(ctx, c);
    unsafe {
        ctx.DrawLine(
            Vector2 { X: cx - r, Y: cy - r },
            Vector2 { X: cx + r, Y: cy + r },
            b,
            1.4,
            None,
        );
        ctx.DrawLine(
            Vector2 { X: cx + r, Y: cy - r },
            Vector2 { X: cx - r, Y: cy + r },
            b,
            1.4,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_vinyl_artwork(
    factory: &ID2D1Factory1,
    ctx: &DrawContext<'_>,
    artwork: &Option<ID2D1Bitmap>,
    cx: f32,
    cy: f32,
    outer_r: f32,
    angle_deg: f32,
    progress: f32,
    accent: [f32; 3],
    alpha: f32,
) {
    let acc_col = luminous_wave_color(accent, 0.92 * alpha);
    draw_ring_arc(
        factory,
        ctx,
        cx,
        cy,
        outer_r - 1.5,
        2.0,
        progress,
        color(1.0, 1.0, 1.0, 0.14 * alpha),
        acc_col,
    );
    let disc_r = outer_r * 0.80;
    if let Some(bmp) = artwork {
        let dest = D2D_RECT_F {
            left: cx - disc_r,
            top: cy - disc_r,
            right: cx + disc_r,
            bottom: cy + disc_r,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: dest,
            radiusX: disc_r,
            radiusY: disc_r,
        };
        if let Ok(geom) = unsafe { factory.CreateRoundedRectangleGeometry(&rr) } {
            let rad = angle_deg.to_radians();
            let (s, c) = rad.sin_cos();
            let rot = Matrix3x2 {
                M11: c,
                M12: s,
                M21: -s,
                M22: c,
                M31: cx - cx * c + cy * s,
                M32: cy - cx * s - cy * c,
            };
            let mut params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: dest,
                geometricMask: ManuallyDrop::new(Some(geom.into())),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            unsafe {
                let mut prev = Matrix3x2::identity();
                ctx.GetTransform(&mut prev);
                ctx.PushLayer(&params, None);
                ctx.SetTransform(&(rot * prev));
                ctx.DrawBitmap(
                    bmp,
                    Some(&dest),
                    alpha,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    None,
                    None,
                );
                ctx.SetTransform(&prev);
                ctx.PopLayer();
                ManuallyDrop::drop(&mut params.geometricMask);
            }
        }
    } else {
        fill_circle(ctx, cx, cy, disc_r, color(0.14, 0.16, 0.22, 0.90 * alpha));
    }
    draw_circle_stroke(ctx, cx, cy, disc_r, 0.9, color(1.0, 1.0, 1.0, 0.20 * alpha));
    fill_circle(ctx, cx, cy, outer_r * 0.22, color(0.05, 0.06, 0.08, 0.95 * alpha));
    draw_circle_stroke(ctx, cx, cy, outer_r * 0.22, 0.8, color(1.0, 1.0, 1.0, 0.22 * alpha));
}

#[allow(clippy::too_many_arguments)]
fn draw_ring_arc(
    factory: &ID2D1Factory1,
    ctx: &DrawContext<'_>,
    cx: f32,
    cy: f32,
    r: f32,
    stroke: f32,
    frac: f32,
    track_col: D2D1_COLOR_F,
    fill_col: D2D1_COLOR_F,
) {
    draw_circle_stroke(ctx, cx, cy, r, stroke, track_col);
    let f = frac.clamp(0.0, 1.0);
    if f <= 0.01 {
        return;
    }
    let steps = ((f * 28.0).ceil() as usize).max(4);
    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return;
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return;
    };
    let b = brush(ctx, fill_col);
    let start_a = -std::f32::consts::FRAC_PI_2;
    let total_a = f * std::f32::consts::TAU;
    unsafe {
        sink.BeginFigure(
            Vector2 {
                X: cx + r * start_a.cos(),
                Y: cy + r * start_a.sin(),
            },
            D2D1_FIGURE_BEGIN_HOLLOW,
        );
        for i in 1..=steps {
            let a = start_a + total_a * (i as f32 / steps as f32);
            sink.AddLine(Vector2 {
                X: cx + r * a.cos(),
                Y: cy + r * a.sin(),
            });
        }
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = sink.Close();
        ctx.DrawGeometry(&path, b, stroke, None);
    }
}

fn draw_battery_glyph(
    ctx: &DrawContext<'_>,
    x: f32,
    cy: f32,
    percent: u8,
    charging: bool,
    alpha: f32,
) {
    let bw = 19.0;
    let bh = 10.0;
    let y0 = cy - bh * 0.5;
    draw_stroke_round_rect(ctx, x, y0, x + bw, y0 + bh, 3.0, 1.0, color(1.0, 1.0, 1.0, 0.45 * alpha));
    fill_round_rect(
        ctx,
        x + bw + 1.0,
        cy - 2.1,
        x + bw + 2.5,
        cy + 2.1,
        0.7,
        color(1.0, 1.0, 1.0, 0.42 * alpha),
    );
    let fill_col = if charging || percent >= 80 {
        color(0.19, 0.82, 0.35, 0.96 * alpha)
    } else if percent <= 15 {
        color(1.0, 0.27, 0.23, 0.96 * alpha)
    } else if percent <= 25 {
        color(1.0, 0.70, 0.25, 0.96 * alpha)
    } else {
        neutral(0.94 * alpha)
    };
    let frac = (percent as f32 / 100.0).clamp(0.10, 1.0);
    fill_round_rect(
        ctx,
        x + 1.6,
        y0 + 1.6,
        x + 1.6 + (bw - 3.2) * frac,
        y0 + bh - 1.6,
        1.5,
        fill_col,
    );
    if charging {
        let bolt = brush(ctx, color(1., 1., 1., alpha));
        let points = [(11., -4.), (8., 0.), (11., 0.), (8., 4.)];
        for segment in points.windows(2) {
            let point = |(dx, dy)| Vector2 { X: x + dx, Y: cy + dy };
            unsafe { ctx.DrawLine(point(segment[0]), point(segment[1]), bolt, 1.5, None) };
        }
    }
}

fn point_in_rect(pt: [f32; 2], l: f32, t: f32, r: f32, b: f32) -> bool {
    pt[0] >= l && pt[0] <= r && pt[1] >= t && pt[1] <= b
}

fn neutral(alpha: f32) -> D2D1_COLOR_F {
    color(1., 1., 1., alpha)
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn brush<'a>(ctx: &'a DrawContext<'_>, c: D2D1_COLOR_F) -> &'a ID2D1SolidColorBrush {
    // All helpers issue their draw before requesting the next color.
    unsafe { ctx.solid.SetColor(&c) };
    ctx.solid
}

fn fill_round_rect(
    ctx: &DrawContext<'_>,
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
    let b = brush(ctx, c);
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
        ctx.FillRoundedRectangle(&rr, b);
    }
}

fn draw_stroke_round_rect(
    ctx: &DrawContext<'_>,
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
    let b = brush(ctx, c);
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
        ctx.DrawRoundedRectangle(&rr, b, stroke, None);
    }
}

fn fill_circle(ctx: &DrawContext<'_>, x: f32, y: f32, r: f32, c: D2D1_COLOR_F) {
    let b = brush(ctx, c);
    let e = D2D1_ELLIPSE {
        point: Vector2 { X: x, Y: y },
        radiusX: r,
        radiusY: r,
    };
    unsafe {
        ctx.FillEllipse(&e, b);
    }
}

fn draw_circle_stroke(
    ctx: &DrawContext<'_>,
    x: f32,
    y: f32,
    r: f32,
    stroke: f32,
    c: D2D1_COLOR_F,
) {
    let b = brush(ctx, c);
    let e = D2D1_ELLIPSE {
        point: Vector2 { X: x, Y: y },
        radiusX: r,
        radiusY: r,
    };
    unsafe {
        ctx.DrawEllipse(&e, b, stroke, None);
    }
}

#[allow(clippy::too_many_arguments)]
use windows::Win32::Graphics::Direct2D::{
    ID2D1LinearGradientBrush, ID2D1RenderTarget, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, Common::D2D1_GRADIENT_STOP,
};

#[derive(Default)]
struct Gradients {
    fade: std::cell::RefCell<Option<(u32, ID2D1LinearGradientBrush)>>,
    wave: std::cell::OnceCell<Option<ID2D1LinearGradientBrush>>,
}

fn opacity_gradient(ctx: &DrawContext<'_>, stops: &[(f32, f32)]) -> Option<ID2D1LinearGradientBrush> {
    use windows_core::Interface;
    let target = ctx.device.cast::<ID2D1RenderTarget>().ok()?;
    let stops: Vec<_> = stops.iter().map(|&(position, alpha)| D2D1_GRADIENT_STOP {
        position, color: color(1., 1., 1., alpha),
    }).collect();
    unsafe {
        let collection = target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
        target.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: 0., Y: 0. }, endPoint: Vector2 { X: 1., Y: 0. },
        }, None, &collection).ok()
    }
}

fn push_mask(ctx: &DrawContext<'_>, rect: D2D_RECT_F, mask: &ID2D1LinearGradientBrush, start: f32, end: f32) {
    let mut layer = D2D1_LAYER_PARAMETERS1 {
        contentBounds: rect,
        geometricMask: ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: 1.,
        opacityBrush: ManuallyDrop::new(Some(mask.clone().into())),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    unsafe {
        mask.SetStartPoint(Vector2 { X: start, Y: 0. });
        mask.SetEndPoint(Vector2 { X: end, Y: 0. });
        ctx.PushLayer(&layer, None);
        ManuallyDrop::drop(&mut layer.opacityBrush);
    }
}

fn push_wave(ctx: &DrawContext<'_>, rect: D2D_RECT_F, x: f32) -> bool {
    let mask = ctx.gradients.wave.get_or_init(|| opacity_gradient(ctx, &[(0., 0.78), (0.5, 1.), (1., 0.78)]));
    let Some(mask) = mask else { return false };
    push_mask(ctx, rect, mask, x - 52., x + 52.);
    true
}

fn push_fade(ctx: &DrawContext<'_>, rect: D2D_RECT_F) -> bool {
    let width = (rect.right - rect.left).round() as u32;
    let mut cache = ctx.gradients.fade.borrow_mut();
    if cache.as_ref().is_none_or(|(w, _)| *w != width) {
        let edge = (14. / width as f32).min(0.45);
        *cache = opacity_gradient(ctx, &[(0., 0.), (edge, 1.), (1. - edge, 1.), (1., 0.)]).map(|brush| (width, brush));
    }
    let Some((_, mask)) = cache.as_ref() else { return false };
    push_mask(ctx, rect, mask, rect.left, rect.right);
    true
}

fn draw_marquee_text(
    ctx: &DrawContext<'_>,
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
    let Some(layout) = ctx.layout(text, fmt, 4000.0, rect.bottom - rect.top) else { return };
    let mut metrics = DWRITE_TEXT_METRICS::default();
    if unsafe { layout.GetMetrics(&mut metrics) }.is_err() {
        return;
    }
    let measured_w = metrics.widthIncludingTrailingWhitespace;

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

    ctx.scrolling.set(true);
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

    let b = brush(ctx, c);
    let masked = push_fade(ctx, rect);
    unsafe {
        if !masked { ctx.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
        for copy_idx in 0..2 {
            let x0 = rect.left + offset_x + copy_idx as f32 * loop_dist;
            if x0 > rect.right || x0 + measured_w + 16.0 < rect.left {
                continue;
            }
            ctx.DrawTextLayout(
                Vector2 { X: x0, Y: rect.top },
                &layout,
                b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        if masked { ctx.PopLayer(); } else { ctx.PopAxisAlignedClip(); }
    }
}

fn draw_text(
    ctx: &DrawContext<'_>,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    c: D2D1_COLOR_F,
) {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let b = brush(ctx, c);
    let Some(layout) = ctx.layout(text, fmt, rect.right - rect.left, rect.bottom - rect.top)
    else { return };
    unsafe {
        ctx.DrawTextLayout(
            Vector2 { X: rect.left, Y: rect.top },
            &layout,
            b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn awake_label(locale: &island_core::i18n::Locale, on: bool, seconds: Option<u32>) -> String {
    if on && let Some(left) = seconds {
        let (h, m, s) = (left / 3600, left / 60 % 60, left % 60);
        let label = locale.t("awake");
        return if h > 0 { format!("{label} {h}:{m:02}:{s:02}") }
            else { format!("{label} {m:02}:{s:02}") };
    }
    format!("{} · {}", locale.t("awake"), locale.t(if on { "on" } else { "off" }))
}

fn fmt_ms(ms: i64) -> String {
    let total = (ms.max(0) / 1000) as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m:02}:{s:02}")
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    #[ignore = "uses Direct2D with the WARP software device"]
    fn software_bitmap_cache_turnover() -> Result<()> {
        let device = crate::dcomp::DCompContext::software(96, 48, 1.)?;
        let mut ui = UiPass::new(&device.dwrite_factory)?;
        let ctx = &device.d2d_ctx;
        let mut media = MediaState {
            artwork_w: 256,
            artwork_h: 256,
            artwork_rgba: Some(vec![255; 256 * 256 * 4].into()),
            ..Default::default()
        };
        let mut rgba = vec![128; 64 * 64 * 4];
        for revision in 1..=128 {
            media.artwork_rev = revision;
            ui.retain_artwork(revision);
            assert!(ui.artwork_cache.is_none());
            let cover = ui.ensure_artwork(ctx, &media).unwrap();
            assert_eq!(unsafe { cover.GetPixelSize() }.width, 256);
            rgba[0] = revision as u8;
            let cache = ui.thumbnails.get_mut();
            let thumb = thumbnail(cache, revision, || UiPass::bitmap(ctx, &rgba, 64, 64)).unwrap();
            assert_eq!(unsafe { thumb.GetPixelSize() }.width, 64);
            assert_eq!(cache.len(), THUMBNAIL_LIMIT.min(revision as usize));
        }
        ui.retain_thumbnails(&[]);
        ui.retain_artwork(0);
        assert!(ui.thumbnails.get_mut().is_empty());
        assert!(ui.artwork_cache.is_none());
        Ok(())
    }

    #[test]
    fn recent_thumbnail_survives_and_evicted_bitmap_drops() {
        use std::rc::Rc;
        let mut cache = Vec::new();
        for id in 1..=THUMBNAIL_LIMIT as u64 {
            thumbnail(&mut cache, id, || Some(Rc::new(id))).unwrap();
        }
        let first = Rc::downgrade(&cache[0].1);
        let second = Rc::downgrade(&cache[1].1);
        thumbnail(&mut cache, 1, || panic!("cached image was re-uploaded")).unwrap();
        assert!(thumbnail(&mut cache, 100, || None).is_none());
        assert!(second.upgrade().is_some());
        thumbnail(&mut cache, 100, || Some(Rc::new(100))).unwrap();
        assert_eq!(cache.len(), THUMBNAIL_LIMIT);
        assert!(first.upgrade().is_some());
        assert!(second.upgrade().is_none());
    }

    use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory};

    #[test]
    fn navigation_and_tool_labels_fit_at_rest() -> Result<()> {
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let ui = UiPass::new(&factory)?;
        let mut clipped = Vec::new();
        let mut measure = |label: &str, font: &IDWriteTextFormat, available: f32| -> Result<()> {
            let text: Vec<u16> = label.encode_utf16().collect();
            let layout = unsafe { factory.CreateTextLayout(&text, font, 1000.0, 24.0)? };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            unsafe { layout.GetMetrics(&mut metrics)? };
            if metrics.width > available {
                clipped.push(format!("{label}: {:.1} > {available}", metrics.width));
            }
            Ok(())
        };
        for code in ["en", "vi"] {
            let locale = island_core::i18n::Locale::load(code, 0);
            measure(locale.t("photo_saved_short"), &ui.font_compact_title, 70.)?;
            measure(locale.t("photo_open"), &ui.font_small_center, 72.)?;
            for (key, width) in [
                ("media", 72.0), ("now_playing", 72.0), ("media_paused", 72.0), ("tools", 54.0), ("mixer", 63.0),
                ("agents", 50.0), ("quick_settings", 63.0),
            ] {
                measure(locale.t(key), &ui.font_tab, width - 4.0)?;
            }
            for (key, width) in [
                ("photo_copy_image", 100.0), ("photo_copy", 100.0), ("photo_retake", 96.0),
                ("photo_open", 104.0), ("photo_open_failed", 340.0), ("photo_save", 100.0),
                ("photo_save_recovery", 340.), ("photo_failed", 340.), ("photo_missing", 340.),
                ("photo_retry_save", 100.0), ("photo_permissions", 162.0), ("photo_shoot", 128.0),
                ("camera", 59.), ("quick_pin", 88.), ("shelf", 49.0), ("clips", 59.0), ("notes", 52.0), ("focus", 60.0), ("palette", 66.0),
                ("note_delete", 40.), ("note_task", 64.0), ("note_unpin", 53.0), ("note_save", 48.0), ("note_add", 48.0),
                ("ocr", 54.0), ("copy", 40.0), ("open", 40.0), ("pause", 58.0),
                ("start", 58.0), ("reset", 60.0), ("clear", 54.0), ("add", 58.0), ("audio_master", 64.0), ("audio_muted", 64.0), ("remember_shelf", 57.0), ("saved_shelf", 57.0),
            ] {
                measure(locale.t(key), &ui.font_small_center, width - 4.0)?;
            }
            for (_, label) in locale.focus_presets() {
                measure(label, &ui.font_small_center, 50.)?;
            }
            for tool in island_core::quick::Tool::ALL {
                measure(locale.t(tool.key()), &ui.font_compact_title, 210.)?;
                if tool != island_core::quick::Tool::Hardware {
                    measure(locale.t(tool.key()), &ui.font_small_center, tool.width() - 4.)?;
                }
            }
            for key in ["awake_30", "awake_60", "awake_120"] {
                measure(locale.t(key), &ui.font_small_center, 42.)?;
            }
            for key in ["mic_on_short", "mic_muted_short", "mic_error_short"] {
                measure(locale.t(key), &ui.font_small_center, 57.)?;
            }
            for (seconds, text) in [(7200, "2:00:00"), (3600, "1:00:00"), (3599, "59:59"), (1, "00:01")] {
                let label = awake_label(&locale, true, Some(seconds));
                assert!(label.ends_with(text));
                measure(&label, &ui.font_small_center, 97.)?;
            }
            for key in ["mic_on", "mic_muted", "mic_error"] {
                measure(locale.t(key), &ui.font_small_center, 104.0)?;
            }
            for state in ["on", "off"] {
                let label = format!("{} · {}", locale.t("awake"), locale.t(state));
                measure(&label, &ui.font_small_center, 104.0)?;
            }
            for key in ["auto_hide", "vinyl", "startup"] {
                for state in ["on", "off"] {
                    let label = format!("{} · {}", locale.t(key), locale.t(state));
                    measure(&label, &ui.font_small_center, 108.0)?;
                }
            }
        }
        assert!(clipped.is_empty(), "{clipped:?}");
        Ok(())
    }
}
