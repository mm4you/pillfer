use super::*;

pub(super) fn surface(ctx: &DrawContext<'_>, z: HitZone, alpha: f32, selected: bool, hover: bool) {
    let fill = if selected {
        neutral(if hover { 0.24 } else { 0.16 } * alpha)
    } else {
        neutral(if hover { 0.17 } else { 0.085 } * alpha)
    };
    fill_round_rect(ctx, z.left, z.top, z.right, z.bottom, 8., fill);
    if hover {
        draw_stroke_round_rect(
            ctx,
            z.left + 0.5,
            z.top + 0.5,
            z.right - 0.5,
            z.bottom - 0.5,
            7.5,
            1.,
            neutral(0.18 * alpha),
        );
    }
}

enum Value<'a> {
    Link(&'a str),
    Toggle(bool),
    Key(&'a str, bool),
}

impl UiPass {
    pub(super) fn preferences(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        a: f32,
        bounds: D2D_RECT_F,
        zones: &mut Vec<HitZone>,
    ) {
        use HitZoneId::*;
        use SettingsPage::*;
        let D2D_RECT_F {
            left, top, right, ..
        } = bounds;
        let t = |key: &'static str| snap.locale.t(key);
        let cfg = snap.config;
        let ink = |opacity| neutral(opacity * a);
        let emphasis = neutral(a);
        let over = |z: HitZone| z.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
        let rect = |x, y, w, h| D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let w = right - left;
        let group = |y, h| fill_round_rect(ctx, left, y, right, y + h, 11., ink(0.055));
        let row_h = if snap.settings == General { 25. } else { 27. };
        let row =
            |zones: &mut Vec<HitZone>, id, label: &str, y: f32, val: Value<'_>, line: bool| {
                let z = HitZone {
                    id,
                    left,
                    top: y,
                    right,
                    bottom: y + row_h,
                };
                let enabled = id != ToggleStartup || !snap.startup_pending;
                if enabled && over(z) {
                    fill_round_rect(ctx, left + 1., y, right - 1., y + row_h, 8., ink(0.09));
                }
                if line {
                    fill_round_rect(ctx, left + 12., y, right - 12., y + 0.75, 0., ink(0.105));
                }
                let limit = match val {
                    Value::Toggle(_) => 54.,
                    Value::Key(..) => 126.,
                    Value::Link(_) => 147.,
                };
                let icon = match id {
                    Settings(Appearance) => Glyph::Palette,
                    Settings(General) => Glyph::SlidersHorizontal,
                    Settings(Pins) => Glyph::LayoutGrid,
                    CycleLanguage => Glyph::Languages,
                    ToggleAutoHide => Glyph::EyeOff,
                    ToggleVinyl => Glyph::Disc3,
                    FollowCursor => Glyph::MousePointer2,
                    ToggleStartup => Glyph::Power,
                    ToggleShape => Glyph::Shapes,
                    ToggleMaterial => Glyph::Layers,
                    ToggleLiveCapture => Glyph::Image,
                    OcrShortcut => Glyph::ScanText,
                    _ => Glyph::Keyboard,
                };
                let inset = if self.glyph(ctx, icon, left + 18., y + row_h * 0.5, a * 0.78) {
                    32.
                } else {
                    12.
                };
                draw_text(
                    ctx,
                    label,
                    &self.font_small,
                    rect(left + inset, y, w - limit - inset, row_h),
                    ink(0.96),
                );
                match val {
                    Value::Toggle(enabled) => {
                        let x = right - 42.;
                        fill_round_rect(
                            ctx,
                            x,
                            y + row_h * 0.5 - 8.,
                            x + 30.,
                            y + row_h * 0.5 + 8.,
                            8.,
                            if enabled { emphasis } else { ink(0.24) },
                        );
                        fill_circle(
                            ctx,
                            x + if enabled { 22. } else { 8. },
                            y + row_h * 0.5,
                            5.5,
                            if enabled {
                                color(0.08, 0.08, 0.08, a)
                            } else {
                                ink(0.94)
                            },
                        );
                    }
                    Value::Link(text) => {
                        draw_text(
                            ctx,
                            text,
                            &self.font_small_right,
                            rect(right - 145., y, 117., row_h),
                            ink(0.74),
                        );
                        draw_text(
                            ctx,
                            "›",
                            &self.font_compact_title,
                            rect(right - 18., y, 13., row_h),
                            ink(0.76),
                        );
                    }
                    Value::Key(text, unavailable) => {
                        if unavailable {
                            self.glyph(ctx, Glyph::TriangleAlert, right - 19., y + row_h * 0.5, a);
                        }
                        draw_text(ctx, text, &self.font_small_right,
                            rect(right - 126., y, if unavailable { 94. } else { 114. }, row_h),
                            if unavailable { color(1., 0.76, 0.57, a) } else { emphasis });
                    }
                }
                if enabled {
                    zones.push(z);
                }
            };
        let shape = t(if cfg.shape_mode == ShapeMode::FloatingPill {
            "pill"
        } else {
            "notch"
        });
        let material = t(if cfg.material_mode == MaterialMode::LiquidGlass {
            "glass"
        } else {
            "obsidian"
        });
        let language = match cfg.language.as_str() {
            "auto" => t("auto"),
            "vi" => t("lang_vi"),
            "en" => t("lang_en"),
            code => code,
        };
        if snap.settings == Home {
            group(top, 81.);
            row(
                zones,
                Settings(Appearance),
                t("settings_style"),
                top,
                Value::Link(material),
                false,
            );
            row(
                zones,
                Settings(General),
                t("settings_general"),
                top + 27.,
                Value::Link(language),
                true,
            );
            let count = format!(
                "{} / {}",
                cfg.quick_tools.len(),
                island_core::quick::Tool::ALL.len()
            );
            row(
                zones,
                Settings(Pins),
                t("quick_bar"),
                top + 54.,
                Value::Link(&count),
                true,
            );
            return;
        }
        let back = HitZone {
            id: Settings(Home),
            left,
            top,
            right: left + 85.,
            bottom: top + 25.,
        };
        if over(back) {
            surface(ctx, back, a, false, true);
        }
        draw_text(
            ctx,
            &format!("‹  {}", t("settings_back")),
            &self.font_small,
            rect(left + 5., top, 80., 25.),
            emphasis,
        );
        zones.push(back);
        let title = if snap.settings == Appearance {
            "settings_style"
        } else {
            "settings_general"
        };
        draw_text(
            ctx,
            t(title),
            &self.font_tab,
            rect(left + 85., top, w - 170., 25.),
            ink(1.),
        );
        if snap.settings == General {
            group(top + 31., 125.);
            row(
                zones,
                CycleLanguage,
                t("language"),
                top + 31.,
                Value::Link(language),
                false,
            );
            for (i, (id, key, on)) in [
                (ToggleAutoHide, "auto_hide_idle", cfg.auto_hide_when_idle),
                (ToggleVinyl, "tray_vinyl", cfg.vinyl_artwork),
                (FollowCursor, "tray_follow", cfg.follow_mouse_monitor),
                (ToggleStartup, "tray_start", cfg.run_at_startup),
            ]
            .into_iter()
            .enumerate()
            {
                row(
                    zones,
                    id,
                    t(if id == ToggleStartup && snap.startup_pending { "startup_applying" } else { key }),
                    top + 56. + 25. * i as f32,
                    Value::Toggle(on),
                    true,
                );
            }
            let unavailable = cfg.palette_unavailable || cfg.ocr_unavailable;
            draw_text(
                ctx,
                t(if unavailable {
                    "key_unavailable"
                } else if snap.shortcut_error {
                    "key_conflict"
                } else {
                    "shortcuts"
                }),
                &self.font_small,
                rect(left + 4., top + 157., w - 8., 21.),
                if snap.shortcut_error || unavailable {
                    color(1., 0.67, 0.56, a)
                } else {
                    ink(0.76)
                },
            );
            group(top + 179., 50.);
            row(
                zones,
                PaletteShortcut,
                t("tray_palette"),
                top + 179.,
                Value::Key(cfg.palette_keys(), cfg.palette_unavailable),
                false,
            );
            row(
                zones,
                OcrShortcut,
                t("tray_ocr"),
                top + 204.,
                Value::Key(cfg.ocr_keys(), cfg.ocr_unavailable),
                true,
            );
            return;
        }
        let step = (w + 4.) / 4.;
        for (i, theme) in island_core::config::Theme::ALL.into_iter().enumerate() {
            let x = left + i as f32 * step;
            let z = HitZone {
                id: Theme(theme),
                left: x,
                top: top + 31.,
                right: x + step - 4.,
                bottom: top + 58.,
            };
            surface(ctx, z, a, cfg.theme == theme, over(z));
            draw_text(
                ctx,
                t(theme.key()),
                &self.font_small_center,
                rect(x, z.top, step - 4., 27.),
                ink(0.98),
            );
            zones.push(z);
        }
        let glass = cfg.material_mode == MaterialMode::LiquidGlass;
        group(top + 66., if glass { 81. } else { 54. });
        row(
            zones,
            ToggleShape,
            t("tray_shape"),
            top + 66.,
            Value::Link(shape),
            false,
        );
        row(
            zones,
            ToggleMaterial,
            t("tray_material"),
            top + 93.,
            Value::Link(material),
            true,
        );
        if glass {
            let capture = if !cfg.live_backdrop_capture {
                "wallpaper"
            } else if snap.live_capture_active {
                "live"
            } else {
                "fallback"
            };
            row(
                zones,
                ToggleLiveCapture,
                t("tray_background"),
                top + 120.,
                Value::Link(t(capture)),
                true,
            );
        }
        for (id, key, offset, frac, value) in [
            (
                RefractionBar,
                "refraction",
                164.,
                cfg.glass_refraction_strength / 2.5,
                format!("{:.2}", cfg.glass_refraction_strength),
            ),
            (
                WidthBar,
                "compact_width",
                if glass { 191. } else { 137. },
                f32::from(cfg.compact_extra_width) / 80.,
                format!("+{}", cfg.compact_extra_width),
            ),
        ] {
            if id == RefractionBar && !glass {
                continue;
            }
            let y = top + offset;
            draw_text(
                ctx,
                t(key),
                &self.font_small,
                rect(left + 4., y - 11., 87., 22.),
                ink(0.95),
            );
            self.draw_jelly_slider(
                ctx,
                snap,
                id,
                left + 96.,
                right - 47.,
                y,
                frac,
                &value,
                a,
                zones,
            );
            draw_text(
                ctx,
                &value,
                &self.font_small_right,
                rect(right - 42., y - 11., 38., 22.),
                ink(0.78),
            );
        }
    }
}
