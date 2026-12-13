use anyhow::Result;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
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
use windows::Win32::Graphics::Dxgi::{
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows_core::Interface;

#[derive(Default)]
struct FramePermit(bool);

impl FramePermit {
    // A successful wait consumes one slot. Keep it until Present succeeds,
    // including when a frame needs to be retried.
    fn acquire(&mut self, poll: impl FnOnce() -> Result<bool>) -> Result<bool> {
        if !self.0 {
            self.0 = poll()?;
        }
        Ok(self.0)
    }

    fn submitted(&mut self) {
        self.0 = false;
    }
}

struct Composition {
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

pub struct DCompContext {
    window: Option<HWND>,
    latency: OwnedHandle,
    permit: FramePermit,
    pub d3d_device: ID3D11Device,
    pub d3d_ctx: ID3D11DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    pub backbuffer_rtv: Option<ID3D11RenderTargetView>,
    _composition: Option<Composition>,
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
        Self::create(Some(hwnd), phys_w, phys_h, dpi_scale)
    }

    #[cfg(test)]
    pub(crate) fn software(phys_w: u32, phys_h: u32, dpi_scale: f32) -> Result<Self> {
        Self::create(None, phys_w, phys_h, dpi_scale)
    }

    fn create(hwnd: Option<HWND>, phys_w: u32, phys_h: u32, dpi_scale: f32) -> Result<Self> {
        let driver = match hwnd {
            Some(_) => D3D_DRIVER_TYPE_HARDWARE,
            #[cfg(test)]
            None => windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP,
            #[cfg(not(test))]
            None => anyhow::bail!("Missing presentation window"),
        };
        let mut d3d_device = None;
        let mut d3d_ctx = None;
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_ctx),
            )?;
        }
        let d3d_device =
            d3d_device.ok_or_else(|| anyhow::anyhow!("D3D11CreateDevice returned None"))?;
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
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
        };

        let swap_chain =
            unsafe { dxgi_factory.CreateSwapChainForComposition(&d3d_device, &sc_desc, None)? };

        let chain: IDXGISwapChain2 = swap_chain.cast()?;
        let latency = unsafe {
            chain.SetMaximumFrameLatency(1)?;
            let h = chain.GetFrameLatencyWaitableObject();
            anyhow::ensure!(!h.is_invalid(), "Missing DXGI frame latency handle");
            OwnedHandle::from_raw_handle(h.0)
        };

        // Offscreen tests never create a desktop target or submit a DWM visual.
        let composition = if let Some(hwnd) = hwnd {
            let dcomp_device: IDCompositionDevice =
                unsafe { DCompositionCreateDevice(&dxgi_device)? };
            let dcomp_target = unsafe { dcomp_device.CreateTargetForHwnd(hwnd, true)? };
            let dcomp_visual = unsafe { dcomp_device.CreateVisual()? };
            unsafe {
                dcomp_visual.SetContent(&swap_chain)?;
                dcomp_target.SetRoot(&dcomp_visual)?;
                dcomp_device.Commit()?;
            }

            Some(Composition {
                _device: dcomp_device,
                _target: dcomp_target,
                _visual: dcomp_visual,
            })
        } else {
            None
        };

        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
        let d2d_ctx = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let (backbuffer_rtv, d2d_target) =
            Self::create_backbuffer_targets(&d3d_device, &d2d_ctx, &swap_chain, dpi_scale)?;

        Ok(Self {
            latency,
            window: hwnd,
            permit: FramePermit::default(),
            d3d_device,
            d3d_ctx,
            swap_chain,
            backbuffer_rtv: Some(backbuffer_rtv),
            _composition: composition,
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
        let d2d_target =
            unsafe { d2d_ctx.CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&props))? };
        unsafe {
            d2d_ctx.SetTarget(&d2d_target);
            d2d_ctx.SetDpi(dpi, dpi);
        }
        Ok((rtv, d2d_target))
    }

    pub(crate) fn recreate(&mut self, width: u32, height: u32, scale: f32) -> Result<Self> {
        // Only one topmost DirectComposition target can own this HWND.
        self._composition = None;
        Self::create(self.window, width, height, scale)
    }

    pub fn resize(&mut self, phys_w: u32, phys_h: u32, dpi_scale: f32) -> Result<()> {
        let w = phys_w.max(1);
        let h = phys_h.max(1);
        if self.backbuffer_rtv.is_some() && self.d2d_target.is_some()
            && w == self.phys_w && h == self.phys_h && (dpi_scale - self.dpi_scale).abs() < 0.01 {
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
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
            )?;
        }
        let (rtv, d2d_target) = Self::create_backbuffer_targets(
            &self.d3d_device,
            &self.d2d_ctx,
            &self.swap_chain,
            dpi_scale,
        )?;
        self.backbuffer_rtv = Some(rtv);
        self.d2d_target = Some(d2d_target);
        self.phys_w = w;
        self.phys_h = h;
        self.dpi_scale = dpi_scale;
        Ok(())
    }

    pub fn begin_frame(&mut self) -> Result<bool> {
        let handle = HANDLE(self.latency.as_raw_handle());
        self.permit.acquire(|| frame_ready(handle))
    }

    // The visual tree is committed at creation. Only the swap-chain contents change.
    // A full GPU queue should drop a frame, never block the window message pump.
    pub fn try_present(&mut self) -> Result<bool> {
        let presented = self.present_now(1)?;
        if presented {
            self.permit.submitted();
        }
        Ok(presented)
    }

    fn present_now(&self, interval: u32) -> Result<bool> {
        use windows::Win32::Graphics::Dxgi::{
            DXGI_ERROR_WAS_STILL_DRAWING, DXGI_PRESENT_DO_NOT_WAIT,
        };
        let hr = unsafe { self.swap_chain.Present(interval, DXGI_PRESENT_DO_NOT_WAIT) };
        if hr == DXGI_ERROR_WAS_STILL_DRAWING {
            return Ok(false);
        }
        hr.ok()?;
        Ok(true)
    }

    #[cfg(test)]
    pub fn present(&self) -> Result<()> {
        for _ in 0..100 {
            if self.present_now(0)? {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        anyhow::bail!("Presentation timed out")
    }
}

#[cfg(test)]
#[test]
fn busy_queue_skips_gpu_work_and_only_present_releases_the_permit() -> Result<()> {
    let mut permit = FramePermit::default();
    for _ in 0..1000 {
        assert!(!permit.acquire(|| Ok(false))?);
    }
    assert!(permit.acquire(|| Ok(true))?);
    assert!(permit.acquire(|| panic!("do not consume a second slot on retry"))?);
    permit.submitted();
    assert!(!permit.acquire(|| Ok(false))?);
    assert!(permit.acquire(|| anyhow::bail!("lost device")).is_err());
    assert!(permit.acquire(|| Ok(true))?);
    Ok(())
}

fn frame_ready(handle: HANDLE) -> Result<bool> {
    match unsafe { WaitForSingleObject(handle, 0) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(windows_core::Error::from_thread().into()),
    }
}

#[cfg(test)]
#[test]
fn windows_poll_returns_while_resource_is_still_busy() -> Result<()> {
    // A private join handle exercises the actual Windows wait without a display device.
    let (release, hold) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || hold.recv_timeout(std::time::Duration::from_secs(2)));
    let handle = HANDLE(worker.as_raw_handle());
    for _ in 0..100 {
        assert!(!frame_ready(handle)?);
    }
    release.send(())?;
    assert_eq!(unsafe { WaitForSingleObject(handle, 2000) }, WAIT_OBJECT_0);
    assert!(frame_ready(handle)?);
    worker.join().unwrap()?;
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "uses the Windows software rasterizer only"]
fn software_frame_poll() -> Result<()> {
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
    let mut device = DCompContext::software(96, 48, 1.)?;
    let start = Instant::now();
    let mut polls = 0;
    for i in 0..24 {
        if i == 8 {
            device.resize(120, 60, 1.25)?;
        }
        if i == 16 {
            device.resize(96, 48, 1.)?;
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            polls += 1;
            if device.begin_frame()? {
                unsafe {
                    device.d2d_ctx.BeginDraw();
                    device.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                        r: i as f32 / 24.,
                        g: 0.,
                        b: 0.,
                        a: 1.,
                    }));
                    device.d2d_ctx.EndDraw(None, None)?;
                }
                if device.try_present()? {
                    break;
                }
            }
            anyhow::ensure!(
                Instant::now() < deadline,
                "No progress at frame {i} after {polls} polls"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    eprintln!(
        "WARP offscreen: 24 frames, 2 resizes, {polls} polls in {:?}",
        start.elapsed()
    );
    Ok(())
}
