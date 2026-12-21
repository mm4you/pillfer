use crate::backdrop::{BackdropGpuPipeline, compile_shader};
use anyhow::Result;
use island_core::{Config, MaterialMode, OVERSCAN_PX, PillLayout, STAGE_H, STAGE_W};
use std::ffi::c_void;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11VertexShader,
};

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct GlassParams {
    pub stage_info: [f32; 4], // (stage_w, stage_h, overscan_px, dpi_scale)
    pub pill_rect: [f32; 4],  // (center_x, top_y, width, height)
    pub pill_shape: [f32; 4], // (corner_radius, ear_radius, notch_blend, bevel_px)
    pub sub_pill: [f32; 4],   // (sub_center_x, sub_center_y, sub_radius, metaball_k)
    pub optics: [f32; 4],     // (ior_strength, chroma_px, glass_thickness, dome_strength)
    pub lighting: [f32; 4],   // (cursor_x, cursor_y, cursor_intensity, material_blend)
    pub accent: [f32; 4],     // (accent_r, accent_g, accent_b, accent_strength)
    pub tint: [f32; 4],
    pub drop_fx: [f32; 4],
    pub extra: [f32; 4],      // (opacity, time_sec, yield_fade, active_glow)
}

pub struct GlassPass {
    vs_fullscreen: ID3D11VertexShader,
    ps_glass: ID3D11PixelShader,
    cb_glass: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}

impl GlassPass {
    pub fn new(device: &ID3D11Device) -> Result<Self> {
        let vs_blob = compile_shader(include_str!("shaders/fullscreen.hlsl"), "vs_5_0")?;
        let ps_blob = compile_shader(include_str!("shaders/liquid_glass.hlsl"), "ps_5_0")?;

        let mut vs_fullscreen = None;
        let mut ps_glass = None;
        unsafe {
            let vs_bytes = std::slice::from_raw_parts(
                vs_blob.GetBufferPointer() as *const u8,
                vs_blob.GetBufferSize(),
            );
            device.CreateVertexShader(vs_bytes, None, Some(&mut vs_fullscreen))?;
            let ps_bytes = std::slice::from_raw_parts(
                ps_blob.GetBufferPointer() as *const u8,
                ps_blob.GetBufferSize(),
            );
            device.CreatePixelShader(ps_bytes, None, Some(&mut ps_glass))?;
        }
        let vs_fullscreen = vs_fullscreen.ok_or_else(|| anyhow::anyhow!("Glass VS failed"))?;
        let ps_glass = ps_glass.ok_or_else(|| anyhow::anyhow!("Glass PS failed"))?;

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<GlassParams>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb_glass = None;
        unsafe { device.CreateBuffer(&cb_desc, None, Some(&mut cb_glass))? };
        let cb_glass = cb_glass.ok_or_else(|| anyhow::anyhow!("Glass CB failed"))?;

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let mut sampler = None;
        unsafe { device.CreateSamplerState(&samp_desc, Some(&mut sampler))? };
        let sampler = sampler.ok_or_else(|| anyhow::anyhow!("Glass sampler failed"))?;

        Ok(Self {
            vs_fullscreen,
            ps_glass,
            cb_glass,
            sampler,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        phys_w: u32,
        phys_h: u32,
        dpi_scale: f32,
        layout: &PillLayout,
        cfg: &Config,
        material_blend: f32,
        cursor_xy: [f32; 2],
        cursor_intensity: f32,
        accent_rgb: [f32; 3],
        accent_strength: f32,
        opacity: f32,
        yield_fade: f32,
        time_sec: f32,
        drop_fx: [f32; 4],
        backdrop: Option<&BackdropGpuPipeline>,
    ) {
        let params = GlassParams {
            stage_info: [STAGE_W, STAGE_H, OVERSCAN_PX, dpi_scale],
            pill_rect: [
                layout.center_x + layout.reach_x,
                layout.top_y + layout.reach_y,
                layout.width,
                layout.height,
            ],
            pill_shape: [
                layout.corner_radius,
                layout.ear_radius,
                layout.notch_blend,
                cfg.glass_bevel_px.max(4.0),
            ],
            sub_pill: [
                layout.sub_center_x,
                layout.sub_center_y,
                layout.sub_radius,
                layout.metaball_k,
            ],
            optics: [
                cfg.glass_refraction_strength.clamp(0.0, 2.5),
                cfg.glass_chromatic_aberration.clamp(0.0, 4.0) * 1.8,
                cfg.glass_thickness.clamp(2.0, 36.0),
                if cfg.material_mode == MaterialMode::LiquidGlass {
                    0.55
                } else {
                    0.0
                },
            ],
            lighting: [cursor_xy[0], cursor_xy[1], cursor_intensity, material_blend],
            accent: [accent_rgb[0], accent_rgb[1], accent_rgb[2], accent_strength],
            tint: match cfg.theme {
                island_core::config::Theme::Crystal => [0.; 4],
                island_core::config::Theme::Midnight => [0.0, 0.0, 0.0, 0.5],
                island_core::config::Theme::Frosted => [0.76, 0.85, 0.98, 0.24],
                island_core::config::Theme::Amber => [0.9, 0.43, 0.08, 0.22],
            },
            drop_fx,
            extra: [opacity, time_sec, yield_fade, layout.ceiling_meniscus_k],
        };

        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: phys_w as f32,
            Height: phys_h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };

        let clear = [0.0f32, 0.0, 0.0, 0.0];
        unsafe {
            ctx.ClearRenderTargetView(rtv, &clear);
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[vp]));
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.UpdateSubresource(&self.cb_glass, 0, None, &params as *const _ as *const c_void, 0, 0);
            ctx.VSSetShader(&self.vs_fullscreen, None);
            ctx.PSSetShader(&self.ps_glass, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb_glass.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            let srvs = backdrop.map_or([None, None], |textures| {
                [Some(textures.srv_clear.clone()), Some(textures.srv_frost.clone())]
            });
            ctx.PSSetShaderResources(0, Some(&srvs));
            ctx.Draw(3, 0);

            // Unbind SRVs and RTV cleanly before Direct2D BeginDraw()
            let empty_srvs: [Option<ID3D11ShaderResourceView>; 2] = [None, None];
            ctx.PSSetShaderResources(0, Some(&empty_srvs));
            ctx.OMSetRenderTargets(None, None);
        }
    }
}
