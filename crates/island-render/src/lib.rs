pub mod backdrop;
pub mod dcomp;
pub mod glass_pass;
pub mod ui_pass;
#[cfg(test)]
mod quick_action_tests;

use anyhow::Result;
use backdrop::{BackdropCaptureThread, BackdropGpuPipeline, SharedBackdropRect};
use dcomp::DCompContext;
use glass_pass::GlassPass;
use island_core::{HitZone, OVERSCAN_PX, STAGE_H, STAGE_W};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;
use ui_pass::{UiPass, UiSnapshot};
use windows::Win32::Foundation::HWND;

pub struct Renderer {
    dcomp: DCompContext,
    pending_size: Option<(u32, u32, f32)>,
    rebuilding: bool,
    backdrop_gpu: Option<BackdropGpuPipeline>,
    wallpaper_geometry: Option<[i32; 6]>,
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

        let backdrop_rect = SharedBackdropRect {
            left: Arc::new(AtomicIsize::new((stage_screen_left - overscan_phys) as isize)),
            top: Arc::new(AtomicIsize::new((stage_screen_top - overscan_phys) as isize)),
            width: Arc::new(AtomicU32::new((phys_w as i32 + overscan_phys * 2) as u32)),
            height: Arc::new(AtomicU32::new((phys_h as i32 + overscan_phys * 2) as u32)),
            enabled: Arc::new(AtomicBool::new(live_capture_enabled)),
            interval_ms: Arc::new(AtomicU32::new(0)),
        };

        let mut renderer = Self::from_context(dcomp, hwnd, backdrop_rect)?;
        renderer.wallpaper_geometry = Some([
            mon_w,
            mon_h,
            stage_left_rel - overscan_phys,
            stage_top_rel - overscan_phys,
            phys_w as i32 + overscan_phys * 2,
            phys_h as i32 + overscan_phys * 2,
        ]);
        Ok(renderer)
    }

    fn from_context(dcomp: DCompContext, hwnd: HWND, backdrop_rect: SharedBackdropRect) -> Result<Self> {
        let backdrop_capture =
            BackdropCaptureThread::new(hwnd.0 as isize, backdrop_rect.clone(), Vec::new());
        let glass_pass = GlassPass::new(&dcomp.d3d_device)?;
        let ui_pass = UiPass::new(&dcomp.dwrite_factory)?;

        Ok(Self {
            dcomp,
            pending_size: None,
            rebuilding: false,
            backdrop_gpu: None,
            wallpaper_geometry: None,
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
    ) {
        let phys_w = (STAGE_W * dpi_scale).round() as u32;
        let phys_h = (STAGE_H * dpi_scale).round() as u32;
        let overscan_phys = (OVERSCAN_PX * dpi_scale).round() as i32;
        // Apply only the latest requested display size inside the frame retry path.
        self.pending_size = Some((phys_w, phys_h, dpi_scale));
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
    }

    fn prepare_device(&mut self) -> Result<()> {
        if self.rebuilding {
            let (w, h, scale) = self.pending_size.unwrap_or((
                self.dcomp.phys_w, self.dcomp.phys_h, self.dcomp.dpi_scale,
            ));
            let next = self.dcomp.recreate(w, h, scale)?;
            let glass = GlassPass::new(&next.d3d_device)?;
            let ui = UiPass::new(&next.dwrite_factory)?;
            self.backdrop_gpu = None;
            self.glass_pass = glass;
            self.ui_pass = ui;
            self.dcomp = next;
            self.rebuilding = false;
        } else if let Some((w, h, scale)) = self.pending_size {
            self.dcomp.resize(w, h, scale)?;
        }
        self.pending_size = None;
        Ok(())
    }

    pub fn check_device(&mut self) {
        if !self.rebuilding {
            if let Err(reason) = unsafe { self.dcomp.d3d_device.GetDeviceRemovedReason() } {
                tracing::warn!("Graphics device lost: {reason}");
                self.rebuilding = true;
            }
        }
    }

    pub fn note_position(&self, x: f32) -> u32 {
        self.ui_pass.note_position(x)
    }

    pub fn retain_thumbnails(&mut self, clips: &[island_core::ClipEntry]) {
        self.ui_pass.retain_thumbnails(clips);
    }

    pub fn retain_artwork(&mut self, revision: u64) {
        self.ui_pass.retain_artwork(revision);
    }

    pub fn clear_camera(&mut self) { self.ui_pass.camera.borrow_mut().take(); }

    pub fn clear_text_cache(&mut self) {
        self.ui_pass.clear_text_cache();
    }

    pub fn set_live_capture(&mut self, enabled: bool) {
        self.backdrop_capture.set_enabled(enabled);
    }

    pub fn update_capture(&mut self, visible_glass: bool, interactive: bool) -> bool {
        let enabled = visible_glass && self.backdrop_rect.enabled.load(Ordering::Relaxed);
        let interval = capture_interval_ms(enabled, interactive);
        self.backdrop_capture.set_interval(interval);
        self.backdrop_gpu.as_ref().is_some_and(|gpu| self.backdrop_capture.has_update(gpu))
    }

    pub fn has_scrolling_text(&self) -> bool {
        self.ui_pass.scrolling.get()
    }

    pub fn capture_count(&self) -> u32 {
        self.backdrop_capture.capture_count()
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
    ) -> Result<bool> {
        // A retake, disconnect or denied permission can remove the frame
        // without leaving the camera tab. Don't retain its GPU copy on retry.
        if snap.booth.frame.is_none() {
            self.clear_camera();
        }
        self.prepare_device()?;
        if !self.dcomp.begin_frame()? {
            return Ok(false);
        }
        if material_blend >= 1.0 {
            // Obsidian draws the same shape without sampling the glass textures.
            self.backdrop_gpu = None;
        } else if snap.drop_opacity > 0.01 && self.backdrop_gpu.is_none() {
            let gpu = BackdropGpuPipeline::new(&self.dcomp.d3d_device, &self.backdrop_capture)?;
            if let Some(geometry) = self.wallpaper_geometry.take() {
                self.backdrop_capture.load_wallpaper(geometry);
            }
            self.backdrop_gpu = Some(gpu);
        }
        if let Some(gpu) = &mut self.backdrop_gpu {
            gpu.update_and_blur(&self.dcomp.d3d_ctx, &self.backdrop_capture);
        }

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
                 snap.suction.map_or(1.0, |anim| anim.ripple()), 0.0, 0.0],
                self.backdrop_gpu.as_ref(),
            );
        }

        let snap_owned = UiSnapshot {
            live_capture_active: self.is_live_capture_working(),
            cursor_xy,
            ..*snap
        };
        self.ui_pass
            .render(&self.dcomp.d2d_factory, &self.dcomp.d2d_ctx, &snap_owned, zones)?;
        let presented = self.dcomp.try_present()?;
        if presented {
            self.ui_pass.commit_note_line();
        }
        Ok(presented)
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
