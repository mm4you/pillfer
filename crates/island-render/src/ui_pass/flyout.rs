use super::*;
use crate::{dcomp::DCompContext, glass_pass::GlassPass};
use island_core::i18n::Locale;
use windows::Win32::Foundation::HWND;

pub const WIDTH: f32 = 320.;
pub const TOP: f32 = 39.;
pub const ROW: f32 = 30.;
pub const KEYS: [&str; 11] = [
    "tray_palette",
    "tray_ocr",
    "notes",
    "camera",
    "tray_shape",
    "tray_material",
    "tray_auto",
    "tray_dodge",
    "tray_full",
    "tray_more",
    "tray_quit",
];
pub const HEIGHT: f32 = TOP + ROW * KEYS.len() as f32 + 9.;

pub struct Flyout {
    device: DCompContext,
    glass: GlassPass,
    ui: UiPass,
    solid: ID2D1SolidColorBrush,
    action_icons: [[std::cell::OnceCell<Option<TabIcon>>; 3]; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionRow {
    pub label: String,
    pub icon: char,
    pub checked: Option<bool>,
    pub forward: bool,
    pub shortcut: Option<&'static str>,
}

pub struct State {
    pub options: Vec<OptionRow>,
    pub row: Option<usize>,
    pub open: f32,
    pub switches: [f32; 3],
    pub light: bool,
    pub update: bool,
    pub from_left: bool,
    pub from_top: bool,
}

impl State {
    pub fn transform(&self, open: f32) -> (f32, f32, f32) {
        let scale = 0.90 + open.min(1.05) * 0.10;
        let x = if self.from_left { 0. } else { WIDTH };
        let y = if self.from_top { 0. } else { HEIGHT };
        (scale, x, y)
    }
}

impl Flyout {
    pub fn new(hwnd: HWND, scale: f32) -> Result<Self> {
        let device = DCompContext::new(
            hwnd,
            (WIDTH * scale).ceil() as u32,
            (HEIGHT * scale).ceil() as u32,
            scale,
        )?;
        Self::with_device(device)
    }

    fn with_device(device: DCompContext) -> Result<Self> {
        let ui = UiPass::new(&device.dwrite_factory)?;
        let glass = GlassPass::new(&device.d3d_device)?;
        let solid = unsafe {
            device
                .d2d_ctx
                .CreateSolidColorBrush(&color(1., 1., 1., 1.), None)?
        };
        Ok(Self {
            device,
            glass,
            ui,
            solid,
            action_icons: Default::default(),
        })
    }

    pub fn draw(&mut self, cfg: &Config, locale: &Locale, state: &State) -> Result<bool> {
        let dev = &mut self.device;
        if !dev.begin_frame()? {
            return Ok(false);
        }
        let a = state.open.clamp(0., 1.);
        let (scale, x, y) = state.transform(state.open);
        let layout = PillLayout {
            center_x: x + (WIDTH * 0.5 - x) * scale,
            top_y: y * (1. - scale) + 2.,
            width: WIDTH * scale - 4.,
            height: HEIGHT * scale - 4.,
            corner_radius: 16.,
            ..Default::default()
        };
        let target = dev
            .backbuffer_rtv
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No tray render target"))?;
        self.glass.render(
            &dev.d3d_ctx,
            target,
            dev.phys_w,
            dev.phys_h,
            dev.dpi_scale,
            &layout,
            cfg,
            if cfg.material_mode == MaterialMode::Obsidian {
                1.
            } else {
                0.
            },
            [0.; 2],
            0.,
            [0.; 3],
            0.,
            a,
            1.,
            0.,
            [0., 1., 0., 0.],
            None,
        );
        let ui = &self.ui;
        let ctx = &DrawContext {
            device: &dev.d2d_ctx,
            dwrite: &ui.dwrite,
            layouts: &ui.layouts,
            scrolling: &ui.scrolling,
            gradients: &ui.gradients,
            solid: &self.solid,
        };
        unsafe {
            ctx.BeginDraw();
            ctx.SetTransform(&Matrix3x2::scale_around(
                scale,
                scale,
                Vector2 { X: x, Y: y },
            ));
        }
        let light = state.light && cfg.material_mode == MaterialMode::LiquidGlass;
        if light {
            fill_round_rect(
                ctx,
                3.,
                3.,
                WIDTH - 3.,
                HEIGHT - 3.,
                15.,
                neutral(0.95 * a),
            );
        }
        let ink = |opacity| {
            if light {
                color(0.05, 0.08, 0.12, opacity * a)
            } else {
                color(1., 1., 1., opacity * a)
            }
        };
        draw_text(
            ctx,
            concat!("Pillfer   v", env!("CARGO_PKG_VERSION")),
            &ui.font_title,
            D2D_RECT_F {
                left: 18.,
                top: 7.,
                right: WIDTH - 16.,
                bottom: TOP,
            },
            ink(0.85),
        );
        if state.update {
            fill_circle(ctx, WIDTH - 22., 22., 3.5, color(0.16, 0.8, 0.46, a));
        }
        let icons = [
            '\u{E721}', '\u{E722}', '\u{E70B}', '\u{E114}', '\u{E91B}', '\u{E790}', '\u{E7B3}',
            '\u{E7C9}', '\u{E740}', '\u{E713}', '\u{E7E8}',
        ];
        let count = if state.options.is_empty() {
            KEYS.len()
        } else {
            state.options.len()
        };
        for i in 0..count {
            let option = state.options.get(i);
            let key = KEYS[i];
            let top = TOP + i as f32 * ROW;
            let cy = top + ROW * 0.5;
            if if option.is_some() {
                i == 1
            } else {
                [0, 4, 9].contains(&i)
            } {
                fill_round_rect(ctx, 16., top - 0.5, WIDTH - 16., top + 0.5, 0.5, ink(0.11));
            }
            if state.row == Some(i) {
                fill_round_rect(ctx, 8., top + 1., WIDTH - 8., top + ROW - 1., 9., ink(0.13));
            }
            let action_icon = option.is_none()
                && (1..=3).contains(&i)
                && self.action_icons[usize::from(light)][i - 1]
                    .get_or_init(|| {
                        let svg = [
                            include_str!("../../assets/tool-icons/scan-text.svg"),
                            include_str!("../../assets/tool-icons/sticky-note.svg"),
                            include_str!("../../assets/tool-icons/camera.svg"),
                        ][i - 1];
                        if light {
                            TabIcon::new(ctx, svg.replace("#ffffff", "#0d141f").as_bytes())
                        } else {
                            TabIcon::new(ctx, svg.as_bytes())
                        }
                    })
                    .as_ref()
                    .is_some_and(|icon| {
                        icon.draw(24.5 - ICON_SIZE * 0.5, cy - ICON_SIZE * 0.5, 0.8 * a)
                    });
            if !action_icon {
                let icon = option.map_or(icons[i], |row| row.icon);
                draw_text(
                    ctx,
                    icon.encode_utf8(&mut [0; 4]),
                    &ui.font_speaker,
                    D2D_RECT_F {
                        left: 14.,
                        top,
                        right: 35.,
                        bottom: top + ROW,
                    },
                    ink(0.72),
                );
            }
            draw_text(
                ctx,
                option.map_or_else(|| locale.t(key), |row| row.label.as_str()),
                &ui.font_compact_title,
                D2D_RECT_F {
                    left: 43.,
                    top,
                    right: if option.is_none() && matches!(i, 4 | 5) {
                        WIDTH - 171.
                    } else if option.is_some_and(|row| row.shortcut.is_some()) {
                        WIDTH - 130.
                    } else if option.is_none() && i <= 2 {
                        WIDTH - 109.
                    } else {
                        WIDTH - 46.
                    },
                    bottom: top + ROW,
                },
                ink(0.96),
            );
            if let Some(row) = option {
                if let Some(shortcut) = row.shortcut {
                    draw_text(
                        ctx,
                        shortcut,
                        &ui.font_small_right,
                        D2D_RECT_F {
                            left: WIDTH - 128.,
                            top,
                            right: WIDTH - 40.,
                            bottom: top + ROW,
                        },
                        ink(0.68),
                    );
                }
                if row.forward || row.checked == Some(true) {
                    draw_text(
                        ctx,
                        if row.forward { "›" } else { "✓" },
                        &ui.font_title,
                        D2D_RECT_F {
                            left: WIDTH - 34.,
                            top,
                            right: WIDTH - 10.,
                            bottom: top + ROW,
                        },
                        ink(if row.forward { 0.7 } else { 1. }),
                    );
                }
            } else if (6..=8).contains(&i) {
                let t = state.switches[i - 6].clamp(0., 1.);
                fill_round_rect(
                    ctx,
                    WIDTH - 48.,
                    cy - 8.,
                    WIDTH - 18.,
                    cy + 8.,
                    8.,
                    ink(0.25),
                );
                fill_round_rect(
                    ctx,
                    WIDTH - 48.,
                    cy - 8.,
                    WIDTH - 18.,
                    cy + 8.,
                    8.,
                    ink(t),
                );
                let knob = if (t >= 0.5) == light { neutral(a) } else { color(0.08, 0.08, 0.08, a) };
                fill_circle(ctx, WIDTH - 40. + 14. * t, cy, 6., knob);
            } else if i == 4 || i == 5 {
                let (keys, second) = if i == 4 {
                    (["pill", "notch"], cfg.shape_mode == ShapeMode::MacBookNotch)
                } else {
                    (
                        ["glass", "obsidian"],
                        cfg.material_mode == MaterialMode::Obsidian,
                    )
                };
                for (index, label) in keys.into_iter().enumerate() {
                    let left = WIDTH - 167. + 76. * index as f32;
                    let selected = index == usize::from(second);
                    fill_round_rect(
                        ctx,
                        left,
                        cy - 10.,
                        left + 74.,
                        cy + 10.,
                        7.,
                        ink(if selected { 0.24 } else { 0.06 }),
                    );
                    draw_text(
                        ctx,
                        locale.t(label),
                        &ui.font_small_center,
                        D2D_RECT_F {
                            left,
                            top,
                            right: left + 74.,
                            bottom: top + ROW,
                        },
                        ink(1.),
                    );
                }
            } else {
                let hint = match i {
                    0 if !cfg.palette_unavailable => cfg.palette_keys(),
                    1 if !cfg.ocr_unavailable => cfg.ocr_keys(),
                    2 if cfg.notes_hotkey => "Ctrl+Shift+N",
                    9 => "›",
                    _ => "",
                };
                draw_text(
                    ctx,
                    hint,
                    &ui.font_small_right,
                    D2D_RECT_F {
                        left: WIDTH - 103.,
                        top,
                        right: WIDTH - 18.,
                        bottom: top + ROW,
                    },
                    ink(0.68),
                );
            }
        }
        unsafe {
            ctx.SetTransform(&Matrix3x2::identity());
            ctx.EndDraw(None, None)?;
        }
        #[cfg(test)]
        if let Some(dir) = std::env::var_os("PILLFER_PREVIEW_DIR") {
            let theme = if light { "light" } else { "dark" };
            let page = if state.options.is_empty() {
                "main"
            } else {
                "more"
            };
            capture(
                dev,
                std::path::PathBuf::from(dir).join(format!("tray-{page}-{theme}.png")),
            )?;
        }
        dev.try_present()
    }
}

#[cfg(test)]
fn capture(device: &DCompContext, path: std::path::PathBuf) -> Result<()> {
    use windows::Win32::Graphics::Direct2D::*;
    let ctx = &device.d2d_ctx;
    let source = device.d2d_target.as_ref().unwrap();
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: source.GetPixelFormat(),
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let size = source.GetPixelSize();
        let staging = ctx.CreateBitmap(size, None, 0, &props)?;
        staging.CopyFromBitmap(None, source, None)?;
        let mapped = staging.Map(D2D1_MAP_OPTIONS_READ)?;
        let mut frame = image::RgbaImage::new(size.width, size.height);
        for (x, y, pixel) in frame.enumerate_pixels_mut() {
            let p = mapped.bits.add((y * mapped.pitch + x * 4) as usize);
            let a = *p.add(3);
            let straight = |v: u8| {
                if a == 0 {
                    0
                } else {
                    ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                }
            };
            *pixel = image::Rgba([straight(*p.add(2)), straight(*p.add(1)), straight(*p), a]);
        }
        staging.Unmap()?;
        frame.save(path)?;
    }
    Ok(())
}

#[test]
#[ignore = "uses a WARP swap chain"]
fn software_tray() -> Result<()> {
    let device = DCompContext::software(400, 473, 1.25)?;
    let mut panel = Flyout::with_device(device)?;
    for light in [true, false] {
        let locale = Locale::load("vi", 0);
        let mut state = State {
            options: Vec::new(),
            row: Some(2),
            open: 1.,
            switches: [0., 0.5, 1.],
            light,
            update: true,
            from_left: false,
            from_top: false,
        };
        let start = std::time::Instant::now();
        for more in [false, true] {
            if more {
                state.options = [
                    ("settings_back", '\u{E72B}'),
                    ("customize", '\u{E790}'),
                    ("shortcuts", '\u{E765}'),
                    ("awake", '\u{E706}'),
                    ("tray_monitor", '\u{E7F4}'),
                    ("language", '\u{E774}'),
                    ("tray_notice", '\u{EA8F}'),
                    ("tray_start", '\u{E7E8}'),
                    ("update_label", '\u{E895}'),
                    ("tray_config", '\u{E713}'),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (key, icon))| OptionRow {
                    label: if i == 0 {
                        format!("{}   ·   {}", locale.t(key), locale.t("tray_more"))
                    } else {
                        locale.t(key).to_owned()
                    },
                    icon,
                    checked: (i == 6 || i == 7).then_some(i == 6),
                    forward: matches!(i, 1..=5 | 8),
                    shortcut: None,
                })
                .collect();
            }
            while !panel.draw(&Config::default(), &locale, &state)? {
                anyhow::ensure!(start.elapsed().as_secs() < 2, "tray timeout");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }
    Ok(())
}
