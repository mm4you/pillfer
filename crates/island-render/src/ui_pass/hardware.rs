use super::*;
use island_core::hardware::Stats;

impl UiPass {
    pub(super) fn draw_hardware(
        &self,
        ctx: &DrawContext<'_>,
        snap: &UiSnapshot<'_>,
        stats: &Stats,
        alpha: f32,
        left: f32,
        top: f32,
        right: f32,
        zones: &mut Vec<HitZone>,
    ) {
        let t = |k| snap.locale.t(k);
        let white = |a: f32| color(1., 1., 1., alpha * a);
        let label = |s: &str, x: f32, y: f32, r: f32, font: &IDWriteTextFormat, a: f32| {
            draw_text(
                ctx,
                s,
                font,
                D2D_RECT_F {
                    left: x,
                    top: top + y,
                    right: r,
                    bottom: top + y + 20.,
                },
                white(a),
            );
        };
        let mut button = |id, s: &str, x: f32, y: f32, r: f32| {
            let z = HitZone {
                id,
                left: x,
                right: r,
                top: top + y,
                bottom: top + y + 20.,
            };
            let hover = z.contains(snap.cursor_xy[0], snap.cursor_xy[1]);
            fill_round_rect(
                ctx,
                x,
                z.top,
                r,
                z.bottom,
                10.,
                white(if hover { 0.2 } else { 0.11 }),
            );
            label(s, x, y, r, &self.font_small_center, 0.95);
            zones.push(z);
        };
        button(HitZoneId::Hardware, t("hw_back"), left, 0., left + 74.);
        let warn = if snap.battery.has_battery && !snap.battery.on_ac && snap.battery.percent <= 15
        {
            t("hw_bat")
        } else if stats.high_memory() {
            t("hw_ram")
        } else {
            ""
        };
        label(warn, left + 84., 0., left + 150., &self.font_small, 0.95);
        let net = stats
            .network
            .map(|(rx, tx)| format!("↓ {rx:.2}   ↑ {tx:.2} MB/s"))
            .unwrap_or_else(|| "—".into());
        label(
            &format!("{}   {net}", t("hw_net")),
            left + 151.,
            0.,
            right,
            &self.font_small_right,
            0.8,
        );
        let temp = |v: Option<i16>| v.map(|n| format!("{n} °C")).unwrap_or_else(|| "—".into());
        let bar = |x: f32, y: f32, r: f32, p: Option<f64>| {
            fill_round_rect(ctx, x, top + y, r, top + y + 3., 1.5, white(0.13));
            if let Some(v) = p.filter(|v| *v > 0.) {
                fill_round_rect(
                    ctx,
                    x,
                    top + y,
                    x + ((r - x) * (v as f32 / 100.).min(1.)).max(3.),
                    top + y + 3.,
                    1.5,
                    white(0.78),
                );
            }
        };
        let mid = (left + right) * 0.5;
        for (name, x, r, p, c) in [
            (snap.locale.t("cpu_label"), left, mid - 9., stats.cpu, stats.cpu_temp),
            (snap.locale.t("gpu_label"), mid + 9., right, stats.gpu, stats.gpu_temp),
        ] {
            let pct = p.filter(|v| v.is_finite()).map_or("—", |v| snap.locale.percent(v.round() as u8));
            label(
                &format!("{name}   {pct}"),
                x,
                27.,
                r,
                &self.font_small,
                0.98,
            );
            label(&temp(c), x, 27., r, &self.font_small_right, 0.77);
            bar(x, 48., r, p);
        }
        let usage = |used: u64, total: u64| {
            let p = 100. * used as f64 / total.max(1) as f64;
            let gib = 1073741824.;
            (
                format!(
                    "{:.1} / {:.1} GiB    {p:.0}%",
                    used as f64 / gib,
                    total as f64 / gib
                ),
                Some(p),
            )
        };
        let (ram, p) = stats
            .memory
            .map(|(u, n)| usage(u, n))
            .unwrap_or_else(|| ("—".into(), None));
        label(snap.locale.t("ram_label"), left, 57., right, &self.font_small, 0.98);
        label(&ram, left, 57., right, &self.font_small_right, 0.9);
        bar(left, 78., right, p);
        let pages = stats.drives.len().div_ceil(3).max(1);
        let page = snap.drive_page % pages;
        let inset = if self.glyph(ctx,Glyph::HardDrive,left+7.,top+100.,0.7*alpha) {20.} else {0.};
        label(t("hw_disk"), left+inset, 90., mid, &self.font_small, 0.65);
        if pages > 1 {
            button(
                HitZoneId::HardwareNext,
                t("hw_next"),
                mid - 33.,
                90.,
                mid + 33.,
            );
        }
        label(
            t("hw_temp"),
            mid + 34.,
            90.,
            right,
            &self.font_small_right,
            0.65,
        );
        for (i, d) in stats.drives.iter().skip(page * 3).take(3).enumerate() {
            let y = 114. + i as f32 * 25.;
            let kind = match d.solid {
                Some(true) => "SSD ",
                Some(false) => "HDD ",
                None => "",
            };
            label(
                &format!("{kind}{}:", d.letter),
                left,
                y,
                left + 70.,
                &self.font_small,
                0.96,
            );
            label(
                &usage(d.used, d.total).0,
                left + 70.,
                y,
                right - 70.,
                &self.font_small_center,
                0.91,
            );
            label(
                &temp(d.temp),
                right - 68.,
                y,
                right,
                &self.font_small_right,
                0.83,
            );
        }
    }
}
