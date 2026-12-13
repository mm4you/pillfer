pub mod backdrop;
pub mod dcomp;
pub mod glass_pass;
pub mod ui_pass;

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
            parked: Arc::new(AtomicBool::new(false)),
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

    pub fn set_live_capture(&self, enabled: bool) {
        self.backdrop_rect.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_parked(&self, parked: bool) {
        self.backdrop_rect.parked.store(parked, Ordering::Relaxed);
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
    ) -> Result<Vec<HitZone>> {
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
                &self.backdrop_gpu,
            );
        }

        let mut snap_owned = UiSnapshot {
            live_capture_active: self.is_live_capture_working(),
            mode: snap.mode,
            tab: snap.tab,
            tools_sub: snap.tools_sub,
            expand_t: snap.expand_t,
            compact_t: snap.compact_t,
            drop_opacity: snap.drop_opacity,
            yield_fade: snap.yield_fade,
            time_sec: snap.time_sec,
            dt_sec: snap.dt_sec,
            cursor_xy,
            layout: snap.layout,
            config: snap.config,
            media: snap.media,
            audio: snap.audio,
            privacy: snap.privacy,
            battery: snap.battery,
            brightness: snap.brightness,
            agents: snap.agents,
            shelf: snap.shelf,
            clips: snap.clips,
            pomodoro: snap.pomodoro,
            palette: snap.palette,
            toast: snap.toast,
            active_drag_id: snap.active_drag_id,
            drag_vel_x: snap.drag_vel_x,
            volume_hud_alpha: snap.volume_hud_alpha,
        };
        let _ = &mut snap_owned;
        let zones = self
            .ui_pass
            .render(&self.dcomp.d2d_factory, &self.dcomp.d2d_ctx, &snap_owned);
        self.dcomp.present()?;
        Ok(zones)
    }
}

#[cfg(test)]
mod tests {
    use super::backdrop::compile_shader;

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
