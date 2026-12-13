use anyhow::Result;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows_core::Interface;

pub struct DCompContext {
    pub d3d_device: ID3D11Device,
    pub d3d_ctx: ID3D11DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    pub backbuffer_rtv: Option<ID3D11RenderTargetView>,
    pub dcomp_device: IDCompositionDevice,
    pub _dcomp_target: IDCompositionTarget,
    pub _dcomp_visual: IDCompositionVisual,
    pub d2d_factory: ID2D1Factory1,
    pub _d2d_device: ID2D1Device,
    pub d2d_ctx: ID2D1DeviceContext,
    pub d2d_target: Option<ID2D1Bitmap1>,
    pub dwrite_factory: IDWriteFactory,
    pub phys_w: u32,
    pub phys_h: u32,
    pub dpi_scale: f32,
}

impl DCompContext {
    pub fn new(hwnd: HWND, phys_w: u32, phys_h: u32, dpi_scale: f32) -> Result<Self> {
        let mut d3d_device = None;
        let mut d3d_ctx = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_ctx),
            )?;
        }
        let d3d_device = d3d_device.ok_or_else(|| anyhow::anyhow!("D3D11CreateDevice returned None"))?;
        let d3d_ctx = d3d_ctx.ok_or_else(|| anyhow::anyhow!("D3D11 immediate context None"))?;

        let dxgi_device: IDXGIDevice = d3d_device.cast()?;
        let dxgi_adapter = unsafe { dxgi_device.GetAdapter()? };
        let dxgi_factory: IDXGIFactory2 = unsafe { dxgi_adapter.GetParent()? };

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: phys_w.max(1),
            Height: phys_h.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };

        let swap_chain = unsafe { dxgi_factory.CreateSwapChainForComposition(&d3d_device, &sc_desc, None)? };

        let dcomp_device: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
        let dcomp_target = unsafe { dcomp_device.CreateTargetForHwnd(hwnd, true)? };
        let dcomp_visual = unsafe { dcomp_device.CreateVisual()? };
        unsafe {
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;
        }

        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
        let d2d_ctx = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let (backbuffer_rtv, d2d_target) =
            Self::create_backbuffer_targets(&d3d_device, &d2d_ctx, &swap_chain, dpi_scale)?;

        Ok(Self {
            d3d_device,
            d3d_ctx,
            swap_chain,
            backbuffer_rtv: Some(backbuffer_rtv),
            dcomp_device,
            _dcomp_target: dcomp_target,
            _dcomp_visual: dcomp_visual,
            d2d_factory,
            _d2d_device: d2d_device,
            d2d_ctx,
            d2d_target: Some(d2d_target),
            dwrite_factory,
            phys_w: phys_w.max(1),
            phys_h: phys_h.max(1),
            dpi_scale,
        })
    }

    fn create_backbuffer_targets(
        d3d_device: &ID3D11Device,
        d2d_ctx: &ID2D1DeviceContext,
        swap_chain: &IDXGISwapChain1,
        dpi_scale: f32,
    ) -> Result<(ID3D11RenderTargetView, ID2D1Bitmap1)> {
        let backbuffer: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0)? };
        let mut rtv = None;
        unsafe {
            d3d_device.CreateRenderTargetView(&backbuffer, None, Some(&mut rtv))?;
        }
        let rtv = rtv.ok_or_else(|| anyhow::anyhow!("CreateRenderTargetView returned None"))?;

        let dxgi_surface: IDXGISurface = backbuffer.cast()?;
        let dpi = 96.0 * dpi_scale.max(1.0);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let d2d_target = unsafe { d2d_ctx.CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&props))? };
        unsafe {
            d2d_ctx.SetTarget(&d2d_target);
            d2d_ctx.SetDpi(dpi, dpi);
        }
        Ok((rtv, d2d_target))
    }

    pub fn resize(&mut self, phys_w: u32, phys_h: u32, dpi_scale: f32) -> Result<()> {
        let w = phys_w.max(1);
        let h = phys_h.max(1);
        if w == self.phys_w && h == self.phys_h && (dpi_scale - self.dpi_scale).abs() < 0.01 {
            return Ok(());
        }
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.d3d_ctx.OMSetRenderTargets(None, None);
            self.d3d_ctx.Flush();
        }
        self.d2d_target = None;
        self.backbuffer_rtv = None;

        unsafe {
            self.swap_chain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
            )?;
        }
        let (rtv, d2d_target) =
            Self::create_backbuffer_targets(&self.d3d_device, &self.d2d_ctx, &self.swap_chain, dpi_scale)?;
        self.backbuffer_rtv = Some(rtv);
        self.d2d_target = Some(d2d_target);
        self.phys_w = w;
        self.phys_h = h;
        self.dpi_scale = dpi_scale;
        Ok(())
    }

    pub fn present(&self) -> Result<()> {
        unsafe {
            self.swap_chain.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).ok()?;
            self.dcomp_device.Commit()?;
        }
        Ok(())
    }
}
