pub mod backdrop;
pub mod dcomp;
pub mod glass_pass;
pub mod ui_pass;
#[cfg(test)]
mod quick_action_tests;

use anyhow::Result;
use backdrop::{BackdropCaptureThread, BackdropGpuPipeline, SharedBackdropRect, build_wallpaper_fallback};
use dcomp::DCompContext;
use glass_pass::GlassPass;
use island_core::{HitZone, OVERSCAN_PX, STAGE_H, STAGE_W};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;
use ui_pass::{UiPass, UiSnapshot};
use windows::Win32::Foundation::HWND;

pub struct Renderer {
    dcomp: DCompContext,
    backdrop_gpu: BackdropGpuPipeline,
    backdrop_capture: BackdropCaptureThread,
    backdrop_rect: SharedBackdropRect,
    glass_pass: GlassPass,
    ui_pass: UiPass,
}

fn capture_interval_ms(enabled: bool, interactive: bool) -> u32 {
    match (enabled, interactive) {
        (false, _) => 0,
        (true, true) => 25,
        (true, false) => 83,
    }
}

impl Renderer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hwnd: HWND,
        mon_w: i32,
        mon_h: i32,
        stage_left_rel: i32,
        stage_top_rel: i32,
        stage_screen_left: i32,
        stage_screen_top: i32,
        dpi_scale: f32,
        live_capture_enabled: bool,
    ) -> Result<Self> {
        let phys_w = (STAGE_W * dpi_scale).round() as u32;
        let phys_h = (STAGE_H * dpi_scale).round() as u32;
        let overscan_phys = (OVERSCAN_PX * dpi_scale).round() as i32;

        let dcomp = DCompContext::new(hwnd, phys_w, phys_h, dpi_scale)?;

        let initial_bgra = build_wallpaper_fallback(
            mon_w,
            mon_h,
            stage_left_rel - overscan_phys,
            stage_top_rel - overscan_phys,
            phys_w as i32 + overscan_phys * 2,
            phys_h as i32 + overscan_phys * 2,
        );

        let backdrop_gpu = BackdropGpuPipeline::new(&dcomp.d3d_device, &initial_bgra)?;
        let backdrop_rect = SharedBackdropRect {
            left: Arc::new(AtomicIsize::new((stage_screen_left - overscan_phys) as isize)),
            top: Arc::new(AtomicIsize::new((stage_screen_top - overscan_phys) as isize)),
            width: Arc::new(AtomicU32::new((phys_w as i32 + overscan_phys * 2) as u32)),
            height: Arc::new(AtomicU32::new((phys_h as i32 + overscan_phys * 2) as u32)),
            enabled: Arc::new(AtomicBool::new(live_capture_enabled)),
            interval_ms: Arc::new(AtomicU32::new(0)),
        };

        let backdrop_capture =
            BackdropCaptureThread::spawn(hwnd.0 as isize, backdrop_rect.clone(), initial_bgra);
        let glass_pass = GlassPass::new(&dcomp.d3d_device)?;
        let ui_pass = UiPass::new(&dcomp.dwrite_factory)?;

        Ok(Self {
            dcomp,
            backdrop_gpu,
            backdrop_capture,
            backdrop_rect,
            glass_pass,
            ui_pass,
        })
    }

    pub fn update_stage_screen_rect(
        &mut self,
        stage_screen_left: i32,
        stage_screen_top: i32,
        dpi_scale: f32,
    ) -> Result<()> {
        let phys_w = (STAGE_W * dpi_scale).round() as u32;
        let phys_h = (STAGE_H * dpi_scale).round() as u32;
        let overscan_phys = (OVERSCAN_PX * dpi_scale).round() as i32;
        self.dcomp.resize(phys_w, phys_h, dpi_scale)?;
        self.backdrop_rect
            .left
            .store((stage_screen_left - overscan_phys) as isize, Ordering::Relaxed);
        self.backdrop_rect
            .top
            .store((stage_screen_top - overscan_phys) as isize, Ordering::Relaxed);
        self.backdrop_rect
            .width
            .store((phys_w as i32 + overscan_phys * 2) as u32, Ordering::Relaxed);
        self.backdrop_rect
            .height
            .store((phys_h as i32 + overscan_phys * 2) as u32, Ordering::Relaxed);
        Ok(())
    }

    pub fn clear_text_cache(&mut self) {
        self.ui_pass.clear_text_cache();
    }

    pub fn set_live_capture(&self, enabled: bool) {
        self.backdrop_rect.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn update_capture(&self, visible_glass: bool, interactive: bool) -> bool {
        let enabled = visible_glass && self.backdrop_rect.enabled.load(Ordering::Relaxed);
        let interval = capture_interval_ms(enabled, interactive);
        self.backdrop_capture.set_interval(interval);
        enabled && self.backdrop_capture.has_update(&self.backdrop_gpu)
    }

    pub fn is_live_capture_working(&self) -> bool {
        self.backdrop_capture.is_live_working()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        snap: &UiSnapshot<'_>,
        material_blend: f32,
        cursor_xy: [f32; 2],
        cursor_intensity: f32,
        accent_rgb: [f32; 3],
        accent_strength: f32,
        zones: &mut Vec<HitZone>,
    ) -> Result<()> {
        self.backdrop_gpu
            .update_and_blur(&self.dcomp.d3d_ctx, &self.backdrop_capture);

        if let Some(rtv) = &self.dcomp.backbuffer_rtv {
            self.glass_pass.render(
                &self.dcomp.d3d_ctx,
                rtv,
                self.dcomp.phys_w,
                self.dcomp.phys_h,
                self.dcomp.dpi_scale,
                snap.layout,
                snap.config,
                material_blend,
                cursor_xy,
                cursor_intensity,
                accent_rgb,
                accent_strength,
                snap.drop_opacity.clamp(0.0, 1.0),
                snap.yield_fade,
                snap.time_sec,
                [if snap.drop_count > 0 { 1.0 } else { 0.0 },
                 snap.suction.map_or(1.0, |anim| anim.t), 0.0, 0.0],
                &self.backdrop_gpu,
            );
        }

        let snap_owned = UiSnapshot {
            live_capture_active: self.is_live_capture_working(),
            cursor_xy,
            ..*snap
        };
        self.ui_pass
            .render(&self.dcomp.d2d_factory, &self.dcomp.d2d_ctx, &snap_owned, zones)?;
        self.dcomp.present()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::backdrop::compile_shader;

    #[test]
    fn capture_pauses_even_during_hidden_motion() {
        assert_eq!(super::capture_interval_ms(false, true), 0);
        assert_eq!(super::capture_interval_ms(false, false), 0);
        assert_eq!(super::capture_interval_ms(true, false), 83);
        assert_eq!(super::capture_interval_ms(true, true), 25);
    }

    #[test]
    fn compile_all_hlsl_shaders() {
        let vs = compile_shader(include_str!("shaders/fullscreen.hlsl"), "vs_5_0")
            .expect("fullscreen.hlsl failed");
        assert!(unsafe { vs.GetBufferSize() } > 0);

        let blur = compile_shader(include_str!("shaders/blur.hlsl"), "ps_5_0")
            .expect("blur.hlsl failed");
        assert!(unsafe { blur.GetBufferSize() } > 0);

        let glass = compile_shader(include_str!("shaders/liquid_glass.hlsl"), "ps_5_0")
            .expect("liquid_glass.hlsl failed");
        assert!(unsafe { glass.GetBufferSize() } > 0);
    }
}
