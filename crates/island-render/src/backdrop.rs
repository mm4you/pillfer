use anyhow::Result;
use island_core::{Config, OVERSCAN_PX, STAGE_H, STAGE_W};
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_SAMPLER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT,
    ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
    ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, IsWindow, PeekMessageW,
    SPI_GETDESKWALLPAPER, SystemParametersInfoW, TranslateMessage, MSG, PM_REMOVE,
    WS_CHILD, WS_EX_LAYERED, WS_POPUP, WS_VISIBLE,
};
use windows_core::{GUID, PCSTR, s, w};

pub const BACKDROP_W: u32 = ((STAGE_W + OVERSCAN_PX * 2.0) as u32) / 2; // 412
pub const BACKDROP_H: u32 = ((STAGE_H + OVERSCAN_PX * 2.0) as u32) / 2; // 202

#[repr(C)]
#[derive(Clone, Copy)]
struct MagImageHeader {
    width: u32,
    height: u32,
    format: GUID,
    stride: u32,
    offset: u32,
    cb_size: usize,
}

impl MagImageHeader {
    fn sampled_bytes(&self, width: usize, height: usize) -> Option<std::ops::Range<usize>> {
        let stride = self.stride as usize;
        if width == 0 || height == 0 || stride < (self.width as usize).checked_mul(4)? {
            return None;
        }
        let start = self.offset as usize;
        let last_row = (height - 1).checked_mul(stride)?;
        let end = start.checked_add(last_row)?.checked_add(width.checked_mul(4)?)?;
        (end <= self.cb_size && end <= isize::MAX as usize).then_some(start..end)
    }
}

type FnMagInitialize = unsafe extern "system" fn() -> i32;
type FnMagUninitialize = unsafe extern "system" fn() -> i32;
type FnMagSetWindowSource = unsafe extern "system" fn(HWND, RECT) -> i32;
type FnMagSetWindowFilterList = unsafe extern "system" fn(HWND, u32, i32, *const HWND) -> i32;
type MagScalingCallback = unsafe extern "system" fn(
    HWND,
    *mut c_void,
    MagImageHeader,
    *mut c_void,
    MagImageHeader,
    RECT,
    RECT,
    isize,
) -> i32;
type FnMagSetImageScalingCallback = unsafe extern "system" fn(HWND, Option<MagScalingCallback>) -> i32;

const MW_FILTERMODE_EXCLUDE: u32 = 0;

struct MagApi {
    mag_init: FnMagInitialize,
    _mag_uninit: FnMagUninitialize,
    mag_set_source: FnMagSetWindowSource,
    mag_set_filter: FnMagSetWindowFilterList,
    mag_set_callback: FnMagSetImageScalingCallback,
}

unsafe fn load_mag_api() -> Option<MagApi> {
    let module = unsafe { LoadLibraryW(w!("Magnification.dll")) }.ok()?;
    macro_rules! load_fn {
        ($name:expr, $ty:ty) => {{
            let proc = unsafe { GetProcAddress(module, $name) }?;
            unsafe { std::mem::transmute::<_, $ty>(proc) }
        }};
    }
    Some(MagApi {
        mag_init: load_fn!(s!("MagInitialize"), FnMagInitialize),
        _mag_uninit: load_fn!(s!("MagUninitialize"), FnMagUninitialize),
        mag_set_source: load_fn!(s!("MagSetWindowSource"), FnMagSetWindowSource),
        mag_set_filter: load_fn!(s!("MagSetWindowFilterList"), FnMagSetWindowFilterList),
        mag_set_callback: load_fn!(s!("MagSetImageScalingCallback"), FnMagSetImageScalingCallback),
    })
}

struct MagCallbackScratch {
    want_w: u32,
    want_h: u32,
    got: bool,
    downsampled: Vec<u8>,
}

static MAG_SCRATCH: OnceLock<Mutex<MagCallbackScratch>> = OnceLock::new();

fn mag_scratch() -> &'static Mutex<MagCallbackScratch> {
    MAG_SCRATCH.get_or_init(|| {
        Mutex::new(MagCallbackScratch {
            want_w: 0,
            want_h: 0,
            got: false,
            downsampled: Vec::new(),
        })
    })
}

fn clear_capture_scratch() {
    if let Some(scratch) = MAG_SCRATCH.get() && let Ok(mut scratch) = scratch.lock() {
        scratch.want_w = 0;
        scratch.want_h = 0;
        scratch.got = false;
        scratch.downsampled = Vec::new();
    }
}

unsafe extern "system" fn on_mag_image(
    _hwnd: HWND,
    srcdata: *mut c_void,
    srcheader: MagImageHeader,
    _destdata: *mut c_void,
    _destheader: MagImageHeader,
    _unclipped: RECT,
    _clipped: RECT,
    _dirty: isize,
) -> i32 {
    if srcdata.is_null() {
        return 1;
    }
    let _ = std::panic::catch_unwind(|| {
        let Ok(mut scratch) = mag_scratch().try_lock() else {
            return;
        };
        let width = srcheader.width.min(scratch.want_w) as usize;
        let height = srcheader.height.min(scratch.want_h) as usize;
        let Some(range) = srcheader.sampled_bytes(width, height) else {
            return;
        };
        let stride = srcheader.stride as usize;
        // Only expose initialized pixels. The callback's row padding can be uninitialized.
        let row = |y| unsafe {
            std::slice::from_raw_parts(srcdata.cast::<u8>().add(range.start + y * stride), width * 4)
        };
        downsample_capture(width, height, row, &mut scratch.downsampled);
        scratch.got = true;
    });
    1
}

fn downsample_capture<'a>(
    width: usize,
    height: usize,
    row: impl Fn(usize) -> &'a [u8],
    target: &mut Vec<u8>,
) {
    let dst_w = BACKDROP_W as usize;
    let dst_h = BACKDROP_H as usize;
    target.resize(dst_w * dst_h * 4, 255);
    let sx = width as f32 / dst_w as f32;
    let sy = height as f32 / dst_h as f32;
    for y in 0..dst_h {
        let y0 = ((y as f32 * sy) as usize).min(height - 1);
        let y1 = (((y + 1) as f32 * sy) as usize).clamp(y0 + 1, height);
        for x in 0..dst_w {
            let x0 = ((x as f32 * sx) as usize).min(width - 1);
            let x1 = (((x + 1) as f32 * sx) as usize).clamp(x0 + 1, width);
            let (mut b, mut g, mut r, mut n) = (0u32, 0u32, 0u32, 0u32);
            for yy in y0..y1 {
                    for pixel in row(yy)[x0 * 4..x1 * 4].chunks_exact(4) {
                    b += u32::from(pixel[0]);
                    g += u32::from(pixel[1]);
                    r += u32::from(pixel[2]);
                    n += 1;
                }
            }
            let start = (y * dst_w + x) * 4;
            target[start..start + 4].copy_from_slice(&[(b / n) as u8, (g / n) as u8, (r / n) as u8, 255]);
        }
    }
}

#[derive(Clone, Default)]
pub struct SharedBackdropRect {
    pub source: Arc<Mutex<Option<RECT>>>,
    pub enabled: Arc<AtomicBool>,
    pub interval_ms: Arc<AtomicU32>,
}

pub(crate) fn magnifier_source(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    monitor: [i32; 2],
) -> Option<RECT> {
    // Smaller or stretched captures would misalign the sampled pixels with the glass.
    if !(1..=monitor[0].min(3840)).contains(&width)
        || !(1..=monitor[1].min(2160)).contains(&height)
    {
        return None;
    }
    Some(RECT {
        left,
        top,
        right: left.checked_add(width)?,
        bottom: top.checked_add(height)?,
    })
}

#[derive(Default)]
struct CaptureDemand {
    last: Option<(u32, Instant)>,
}

impl CaptureDemand {
    // The UI refreshes its request each loop. If it stops pumping messages,
    // do not keep submitting work to the compositor on its behalf.
    fn active(&mut self, pulse: u32, now: Instant) -> bool {
        if let Some((last, time)) = self.last {
            if last == pulse {
                return now.duration_since(time) < Duration::from_millis(500);
            }
        }
        self.last = Some((pulse, now));
        true
    }
}

fn capture_resources_expired(active: bool, last_grab: Instant, now: Instant) -> bool {
    !active && now.duration_since(last_grab) >= Duration::from_secs(3)
}

fn clear_capture_pixels(recent: &AtomicBool, output: &Mutex<(u64, Vec<u8>)>) {
    recent.store(false, Ordering::Release);
    if let Ok(mut frame) = output.lock() {
        // Keep the revision so a recreated frame cannot alias a previous upload.
        frame.1 = Vec::new();
    }
}

pub struct BackdropCaptureThread {
    pulse: Arc<AtomicU32>,
    pending_hwnd: Option<isize>,
    retry_guard: bool,
    used_guard_retry: bool,
    wallpaper_bgra: Arc<Mutex<(u64, Vec<u8>)>>,
    latest_bgra: Arc<Mutex<(u64, Vec<u8>)>>,
    thread_id: Arc<AtomicU32>,
    rect: SharedBackdropRect,
    stop: Arc<AtomicBool>,
    successful_captures: Arc<AtomicU32>,
    recent_frame: Arc<AtomicBool>,
}

impl BackdropCaptureThread {
    fn pending_file() -> PathBuf {
        Config::app_dir().join("magnifier.pending")
    }

    fn disabled_file() -> PathBuf {
        Config::app_dir().join("magnifier.disabled")
    }

    pub fn mark_clean() {
        let _ = fs::remove_file(Self::pending_file());
    }

    pub fn new(
        island_hwnd: isize,
        rect: SharedBackdropRect,
        initial_fallback: Vec<u8>,
    ) -> Self {
        Self {
            pulse: Arc::new(AtomicU32::new(0)),
            pending_hwnd: Some(island_hwnd),
            retry_guard: false,
            used_guard_retry: false,
            wallpaper_bgra: Arc::new(Mutex::new((1, initial_fallback))),
            latest_bgra: Arc::new(Mutex::new((0, Vec::new()))),
            thread_id: Arc::new(AtomicU32::new(0)),
            rect,
            stop: Arc::new(AtomicBool::new(false)),
            successful_captures: Arc::new(AtomicU32::new(0)),
            recent_frame: Arc::new(AtomicBool::new(false)),
        }
    }

    // Never hold the wallpaper worker's lock across D3D calls.
    fn initial_frame(&self, generate: impl FnOnce() -> Vec<u8>) -> (u64, Vec<u8>) {
        if let Ok(mut frame) = self.wallpaper_bgra.try_lock() {
            if frame.1.is_empty() {
                frame.1 = generate();
            }
            return frame.clone();
        }
        (1, generate())
    }

    pub fn load_wallpaper(&self, geometry: [i32; 6]) {
        let output = Arc::downgrade(&self.wallpaper_bgra);
        let _ = std::thread::Builder::new().name("pillfer-wallpaper".into()).spawn(move || {
            let [mw, mh, x, y, w, h] = geometry;
            let Some(pixels) = build_wallpaper_fallback(mw, mh, x, y, w, h) else { return };
            let Some(output) = output.upgrade() else { return };
            if let Ok(mut frame) = output.lock() {
                *frame = (3, pixels);
            }
        });
    }

    // No magnifier worker, DLL load or crash marker until a visible glass frame requests capture.
    fn start(&mut self, island_hwnd: isize) {
        let retry = std::mem::take(&mut self.retry_guard);
        let can_try_mag = {
            let pending = Self::pending_file();
            let disabled = Self::disabled_file();
            if pending.exists() {
                let _ = fs::write(&disabled, "Disabled after an unclean shutdown during a live capture session");
                if disabled.exists() {
                    let _ = fs::remove_file(&pending);
                }
            }
            if pending.exists() || (disabled.exists() && !retry) {
                tracing::warn!("Magnification.dll paused by crash guard; explicitly enable Live to retry");
                return;
            }
            self.used_guard_retry |= retry && disabled.exists();
            let _ = fs::create_dir_all(Config::app_dir());
            // Keep the disabled marker until a new capture has actually succeeded.
            fs::write(&pending, "active").is_ok()
        };

        let out_buf = Arc::clone(&self.latest_bgra);
        let rect_clone = self.rect.clone();
        let stop_clone = Arc::clone(&self.stop);
        let captures = Arc::clone(&self.successful_captures);
        let recent = Arc::clone(&self.recent_frame);
        let pulse = Arc::clone(&self.pulse);

        let worker_id = self.thread_id.clone();
        if can_try_mag {
            let worker = std::thread::Builder::new()
                .name("aether-magnifier".into())
                .spawn(move || {
                    let Some(api) = (unsafe { load_mag_api() }) else {
                        tracing::warn!("Could not load Magnification.dll; using wallpaper fallback");
                        Self::mark_clean();
                        return;
                    };
                    if unsafe { (api.mag_init)() } == 0 {
                        tracing::warn!("MagInitialize failed; using wallpaper fallback");
                        Self::mark_clean();
                        return;
                    }

                    let mut host_hwnd = HWND::default();
                    let mut mag_hwnd = HWND::default();
                    let mut mag_w: i32 = 0;
                    let mut mag_h: i32 = 0;
                    let exclude_hwnd = HWND(island_hwnd as *mut c_void);

                    use windows::Win32::UI::WindowsAndMessaging::{
                        MsgWaitForMultipleObjectsEx, MWMO_INPUTAVAILABLE, QS_ALLINPUT,
                    };
                    use windows::Win32::System::Threading::GetCurrentThreadId;
                    worker_id.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
                    let mut demand = CaptureDemand::default();
                    let mut last_grab = Instant::now() - Duration::from_secs(1);
                    while !stop_clone.load(Ordering::Acquire) {
                        // Pump any STA messages required by Magnification
                        let mut msg = MSG::default();
                        for _ in 0..64 {
                            if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() { break; }
                            unsafe {
                                let _ = TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                        }

                        let interval = rect_clone.interval_ms.load(Ordering::Acquire);
                        let now = Instant::now();
                        let source = *rect_clone.source.lock().unwrap();
                        let requested = interval != 0 && source.is_some()
                            && demand.active(pulse.load(Ordering::Acquire), now);
                        // Short hide/show transitions can reuse the capture surfaces. While
                        // parked or on wallpaper for longer, release them on their owning thread.
                        if !host_hwnd.0.is_null() && capture_resources_expired(requested, last_grab, now) {
                            unsafe { let _ = DestroyWindow(host_hwnd); }
                            host_hwnd = HWND::default();
                            mag_hwnd = HWND::default();
                            mag_w = 0;
                            mag_h = 0;
                            clear_capture_pixels(&recent, &out_buf);
                            clear_capture_scratch();
                        }

                        let wait_ms = if interval == 0 {
                            1000
                        } else if !requested {
                            250
                        } else {
                            interval.saturating_sub(now.duration_since(last_grab).as_millis() as u32)
                        };
                        if wait_ms > 0 {
                            unsafe {
                                let _ = MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                            }
                            continue;
                        }
                        last_grab = Instant::now();

                        let Some(src_rect) = source else { continue };
                        let rw = src_rect.right - src_rect.left;
                        let rh = src_rect.bottom - src_rect.top;

                        if mag_hwnd.0.is_null()
                            || !unsafe { IsWindow(Some(mag_hwnd)) }.as_bool()
                            || rw != mag_w
                            || rh != mag_h
                        {
                            if !host_hwnd.0.is_null() {
                                unsafe {
                                    let _ = DestroyWindow(host_hwnd);
                                }
                            }
                            mag_w = rw;
                            mag_h = rh;

                            let inst: HINSTANCE = unsafe { GetModuleHandleW(None) }
                                .map(|m| HINSTANCE(m.0))
                                .unwrap_or_default();
                            host_hwnd = unsafe {
                                CreateWindowExW(
                                    WS_EX_LAYERED,
                                    w!("Static"),
                                    w!("AetherGlassHost"),
                                    WS_POPUP,
                                    0,
                                    0,
                                    0,
                                    0,
                                    None,
                                    None,
                                    Some(inst),
                                    None,
                                )
                            }
                            .unwrap_or_default();
                            if host_hwnd.0.is_null() {
                                break;
                            }
                            mag_hwnd = unsafe {
                                CreateWindowExW(
                                    Default::default(),
                                    w!("Magnifier"),
                                    w!("AetherGlassMag"),
                                    WS_CHILD | WS_VISIBLE,
                                    0,
                                    0,
                                    mag_w,
                                    mag_h,
                                    Some(host_hwnd),
                                    None,
                                    Some(inst),
                                    None,
                                )
                            }
                            .unwrap_or_default();
                            if mag_hwnd.0.is_null() {
                                break;
                            }
                            if unsafe { (api.mag_set_callback)(mag_hwnd, Some(on_mag_image)) } == 0 {
                                break;
                            }
                            if unsafe {
                                (api.mag_set_filter)(
                                    mag_hwnd,
                                    MW_FILTERMODE_EXCLUDE,
                                    1,
                                    &exclude_hwnd,
                                )
                            } == 0
                            {
                                break;
                            }
                            tracing::info!(mag_w, mag_h, "Magnification backdrop capture initialized");
                        }

                        {
                            let mut s = mag_scratch().lock().unwrap();
                            s.want_w = rw as u32;
                            s.want_h = rh as u32;
                            s.got = false;
                        }
                        let ok = unsafe { (api.mag_set_source)(mag_hwnd, src_rect) };
                        if ok != 0 {
                            let s = mag_scratch().lock().unwrap();
                            let current_source = rect_clone.source.lock().unwrap();
                            if s.got && *current_source == Some(src_rect) {
                                if let Ok(mut guard) = out_buf.lock() {
                                    if guard.1 != s.downsampled {
                                        guard.1.clone_from(&s.downsampled);
                                        guard.0 += 2;
                                    }
                                    recent.store(true, Ordering::Release);
                                }
                                drop(current_source);
                                if captures.fetch_add(1, Ordering::Relaxed) == 0 && retry {
                                    let _ = fs::remove_file(Self::disabled_file());
                                }
                            }
                        }
                    }

                    worker_id.store(0, Ordering::Release);
                    clear_capture_pixels(&recent, &out_buf);
                    if !host_hwnd.0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(host_hwnd);
                        }
                    }
                    clear_capture_scratch();
                    Self::mark_clean();
                });
            if worker.is_ok() {
                self.pending_hwnd = None;
            } else {
                Self::mark_clean();
            }
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.rect.enabled.store(enabled, Ordering::Release);
        self.retry_guard = enabled && self.pending_hwnd.is_some() && !self.used_guard_retry;
    }

    pub fn set_source(&self, source: Option<RECT>) {
        let mut current = self.rect.source.lock().unwrap();
        if *current != source {
            *current = source;
            self.recent_frame.store(false, Ordering::Release);
        }
    }

    fn wake(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_NULL};
        let id = self.thread_id.load(Ordering::Acquire);
        if id != 0 {
            unsafe { let _ = PostThreadMessageW(id, WM_NULL, WPARAM(0), LPARAM(0)); }
        }
    }

    pub fn set_interval(&mut self, ms: u32) {
        let ms = if ms > 0 && self.rect.enabled.load(Ordering::Acquire)
            && self.rect.source.lock().unwrap().is_some()
        {
            ms
        } else {
            0
        };
        if ms > 0 {
            self.pulse.fetch_add(1, Ordering::Release);
        }
        let changed = self.rect.interval_ms.swap(ms, Ordering::AcqRel) != ms;
        if ms > 0 && (changed || self.retry_guard) {
            if let Some(hwnd) = self.pending_hwnd {
                self.start(hwnd);
                return;
            }
        }
        if changed {
            self.wake();
        }
    }

    fn active_frame(&self) -> &Mutex<(u64, Vec<u8>)> {
        if self.is_live_working() { &self.latest_bgra } else { &self.wallpaper_bgra }
    }

    pub fn has_update(&self, gpu: &BackdropGpuPipeline) -> bool {
        self.active_frame().try_lock()
            .is_ok_and(|frame| !frame.1.is_empty() && frame.0 != gpu.last_uploaded_rev)
    }

    pub fn capture_count(&self) -> u32 {
        self.successful_captures.load(Ordering::Relaxed)
    }

    pub fn is_live_working(&self) -> bool {
        self.rect.enabled.load(Ordering::Relaxed)
            && self.recent_frame.load(Ordering::Acquire)
            && self.thread_id.load(Ordering::Acquire) != 0
    }

    pub fn try_read_latest(&self, last_rev: &mut u64, dst: &mut Vec<u8>) -> bool {
        if let Ok(guard) = self.active_frame().try_lock() {
            if !guard.1.is_empty() && guard.0 != *last_rev {
                *last_rev = guard.0;
                dst.resize(guard.1.len(), 255);
                dst.copy_from_slice(&guard.1);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
#[test]
fn stalled_ui_pauses_capture_until_next_request() {
    let now = Instant::now();
    let mut demand = CaptureDemand::default();
    assert!(demand.active(1, now));
    assert!(demand.active(1, now + Duration::from_millis(499)));
    assert!(!demand.active(1, now + Duration::from_millis(500)));
    assert!(!demand.active(1, now + Duration::from_secs(30)));
    assert!(demand.active(2, now + Duration::from_secs(30)));
    assert!(!capture_resources_expired(false, now, now + Duration::from_millis(2999)));
    assert!(capture_resources_expired(false, now, now + Duration::from_secs(3)));
    assert!(!capture_resources_expired(true, now, now + Duration::from_secs(30)));
}

#[cfg(test)]
#[test]
fn magnifier_samples_padded_rows_and_rejects_incomplete_buffers() {
    let header = MagImageHeader {
        width: 2,
        height: 2,
        format: GUID::zeroed(),
        stride: 12,
        offset: 4,
        cb_size: 24,
    };
    let bytes = [
        99, 99, 99, 99,
        10, 20, 30, 0, 40, 50, 60, 0, 99, 99, 99, 99,
        70, 80, 90, 0, 100, 110, 120, 0,
    ];
    let sample = header.sampled_bytes(2, 2).unwrap();
    assert_eq!(sample, 4..24);
    let mut filtered = Vec::new();
    let row = |y: usize| &bytes[sample.start + y * 12..sample.start + y * 12 + 8];
    downsample_capture(2, 2, row, &mut filtered);
    let at = |x, y| {
        let index = (y * BACKDROP_W as usize + x) * 4;
        &filtered[index..index + 4]
    };
    let right = BACKDROP_W as usize - 1;
    let bottom = BACKDROP_H as usize - 1;
    assert_eq!(at(0, 0), [10, 20, 30, 255]);
    assert_eq!(at(right, 0), [40, 50, 60, 255]);
    assert_eq!(at(0, bottom), [70, 80, 90, 255]);
    assert_eq!(at(right, bottom), [100, 110, 120, 255]);
    for invalid in [
        MagImageHeader { stride: 7, ..header },
        MagImageHeader { offset: 5, ..header },
        MagImageHeader { cb_size: 23, ..header },
        MagImageHeader { cb_size: 0, ..header },
    ] {
        assert!(invalid.sampled_bytes(2, 2).is_none());
    }
    assert!(header.sampled_bytes(0, 2).is_none());
    assert!(header.sampled_bytes(2, 0).is_none());
}

#[cfg(test)]
#[test]
fn magnifier_rejects_a_capture_larger_than_the_selected_monitor() {
    let source_at = |dpi: f32, monitor| {
        let padding = (OVERSCAN_PX * dpi).round() as i32;
        magnifier_source(
            -1920,
            -padding,
            (STAGE_W * dpi).round() as i32 + padding * 2,
            (STAGE_H * dpi).round() as i32 + padding * 2,
            monitor,
        )
    };
    let source = source_at(2.0, [1920, 1080]).unwrap();
    assert_eq!((source.left, source.top, source.right - source.left), (-1920, -64, 1648));
    assert!(source_at(2.4, [1920, 1080]).is_none());
    assert!(source_at(2.4, [2560, 1440]).is_some());
    assert!(source_at(1.0, [1920, 400]).is_none());
    assert!(magnifier_source(0, 0, 1920, 1080, [1920, 1080]).is_some());
    assert!(magnifier_source(i32::MAX, 0, 1, 1, [1920, 1080]).is_none());
}

#[cfg(test)]
#[test]
fn inactive_capture_never_starts_the_magnifier() {
    let rect = SharedBackdropRect::default();
    let mut capture = BackdropCaptureThread::new(1, rect, Vec::new());
    capture.set_interval(25);
    assert_eq!(capture.rect.interval_ms.load(Ordering::Relaxed), 0);
    assert_eq!(capture.pending_hwnd, Some(1));
    capture.rect.enabled.store(true, Ordering::Relaxed);
    capture.set_interval(25);
    assert_eq!(capture.rect.interval_ms.load(Ordering::Relaxed), 0);
    assert_eq!(capture.pending_hwnd, Some(1));
    capture.set_source(magnifier_source(0, 0, 100, 100, [1920, 1080]));
    capture.set_interval(0);
    assert_eq!(capture.pending_hwnd, Some(1));
    assert_eq!(capture.thread_id.load(Ordering::Relaxed), 0);

    assert_eq!(capture.initial_frame(|| vec![33]), (1, vec![33]));
    assert_eq!(capture.initial_frame(|| panic!("regenerated fallback")), (1, vec![33]));
    *capture.latest_bgra.lock().unwrap() = (2, vec![22]);
    let mut rev = 0;
    let mut pixels = Vec::new();
    assert!(capture.try_read_latest(&mut rev, &mut pixels));
    assert_eq!(pixels, [33]);
    capture.successful_captures.store(1, Ordering::Relaxed);
    capture.recent_frame.store(true, Ordering::Relaxed);
    capture.thread_id.store(1, Ordering::Relaxed);
    assert!(capture.try_read_latest(&mut rev, &mut pixels));
    assert_eq!(pixels, [22]);
    capture.set_enabled(false);
    assert!(capture.try_read_latest(&mut rev, &mut pixels));
    assert_eq!(pixels, [33]);
    capture.set_enabled(true);
    assert!(capture.retry_guard);
    capture.used_guard_retry = true;
    capture.set_enabled(true);
    assert!(!capture.retry_guard);
    assert!(capture.try_read_latest(&mut rev, &mut pixels));
    assert_eq!(pixels, [22]);

    clear_capture_pixels(&capture.recent_frame, &capture.latest_bgra);
    assert!(!capture.is_live_working());
    assert_eq!(capture.latest_bgra.lock().unwrap().1.capacity(), 0);
    assert!(capture.try_read_latest(&mut rev, &mut pixels));
    assert_eq!(pixels, [33]);

    *capture.latest_bgra.lock().unwrap() = (4, vec![44]);
    capture.recent_frame.store(true, Ordering::Relaxed);
    assert!(capture.try_read_latest(&mut rev, &mut pixels));
    assert_eq!(pixels, [44]);
    capture.thread_id.store(0, Ordering::Relaxed);
}

impl Drop for BackdropCaptureThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake();
        if self.pending_hwnd.is_none() && self.thread_id.load(Ordering::Acquire) != 0 {
            Self::mark_clean();
        }
    }
}

#[repr(C, align(16))]
struct BlurParams {
    texel_dir: [f32; 4],
}

pub struct BackdropGpuPipeline {
    vs_fullscreen: ID3D11VertexShader,
    ps_blur: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cb_blur: ID3D11Buffer,
    tex_raw: ID3D11Texture2D,
    srv_raw: ID3D11ShaderResourceView,
    tex_temp: ID3D11Texture2D,
    rtv_temp: ID3D11RenderTargetView,
    srv_temp: ID3D11ShaderResourceView,
    tex_clear: ID3D11Texture2D,
    rtv_clear: ID3D11RenderTargetView,
    pub srv_clear: ID3D11ShaderResourceView,
    tex_frost: ID3D11Texture2D,
    rtv_frost: ID3D11RenderTargetView,
    pub srv_frost: ID3D11ShaderResourceView,
    first_blur: bool,
    last_uploaded_rev: u64,
    scratch_bgra: Vec<u8>,
}

// Bytecode is independent of the device. Only cache successful compilations.
pub(crate) fn shader_bytes(
    cache: &'static std::sync::OnceLock<Vec<u8>>,
    source: &str,
    target: &str,
) -> Result<&'static [u8]> {
    if let Some(bytes) = cache.get() {
        return Ok(bytes);
    }
    let blob = compile_shader(source, target)?;
    let bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    };
    Ok(cache.get_or_init(|| bytes.to_vec()))
}

pub(crate) fn fullscreen_shader() -> Result<&'static [u8]> {
    static VS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    shader_bytes(&VS, include_str!("shaders/fullscreen.hlsl"), "vs_5_0")
}

impl BackdropGpuPipeline {
    pub fn new(device: &ID3D11Device, capture: &BackdropCaptureThread) -> Result<Self> {
        static BLUR: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let vs_bytes = fullscreen_shader()?;
        let ps_bytes = shader_bytes(&BLUR, include_str!("shaders/blur.hlsl"), "ps_5_0")?;
        let mut vs_fullscreen = None;
        let mut ps_blur = None;
        unsafe {
            device.CreateVertexShader(vs_bytes, None, Some(&mut vs_fullscreen))?;
            device.CreatePixelShader(ps_bytes, None, Some(&mut ps_blur))?;
        }
        let vs_fullscreen = vs_fullscreen.ok_or_else(|| anyhow::anyhow!("VS create failed"))?;
        let ps_blur = ps_blur.ok_or_else(|| anyhow::anyhow!("Blur PS create failed"))?;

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
        let sampler = sampler.ok_or_else(|| anyhow::anyhow!("Sampler create failed"))?;

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<BlurParams>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cb_blur = None;
        unsafe { device.CreateBuffer(&cb_desc, None, Some(&mut cb_blur))? };
        let cb_blur = cb_blur.ok_or_else(|| anyhow::anyhow!("Blur CB create failed"))?;

        let (revision, pixels) = capture.initial_frame(initial_background);
        anyhow::ensure!(pixels.len() == (BACKDROP_W * BACKDROP_H * 4) as usize, "Invalid backdrop size");
        let (tex_raw, _, srv_raw) = create_tex(device, false, Some(&pixels))?;
        let (tex_temp, rtv_temp, srv_temp) = create_tex(device, true, None)?;
        let (tex_clear, rtv_clear, srv_clear) = create_tex(device, true, None)?;
        let (tex_frost, rtv_frost, srv_frost) = create_tex(device, true, None)?;

        Ok(Self {
            vs_fullscreen,
            ps_blur,
            sampler,
            cb_blur,
            tex_raw,
            srv_raw,
            tex_temp,
            rtv_temp: rtv_temp.unwrap(),
            srv_temp,
            tex_clear,
            rtv_clear: rtv_clear.unwrap(),
            srv_clear,
            tex_frost,
            rtv_frost: rtv_frost.unwrap(),
            srv_frost,
            first_blur: true,
            last_uploaded_rev: revision,
            scratch_bgra: Vec::new(),
        })
    }

    pub fn update_and_blur(
        &mut self,
        ctx: &ID3D11DeviceContext,
        capture: &BackdropCaptureThread,
    ) {
        let changed = capture.try_read_latest(&mut self.last_uploaded_rev, &mut self.scratch_bgra);
        if !changed && !self.first_blur {
            return;
        }
        self.first_blur = false;
        if changed {
            if self.scratch_bgra.len() != (BACKDROP_W * BACKDROP_H * 4) as usize {
                return;
            }
            unsafe {
                ctx.UpdateSubresource(
                    &self.tex_raw,
                    0,
                    None,
                    self.scratch_bgra.as_ptr() as *const c_void,
                    BACKDROP_W * 4,
                    0,
                );
            }
        }

        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: BACKDROP_W as f32,
            Height: BACKDROP_H as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            ctx.RSSetViewports(Some(&[vp]));
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs_fullscreen, None);
            ctx.PSSetShader(&self.ps_blur, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb_blur.clone())]));
        }

        // 1) Light pass -> srv_clear (keeps refracted edge crisp)
        self.run_blur_pass(ctx, &self.srv_raw.clone(), &self.rtv_temp.clone(), [1.0 / BACKDROP_W as f32, 0.0, 0.7, 0.0]);
        self.run_blur_pass(ctx, &self.srv_temp.clone(), &self.rtv_clear.clone(), [0.0, 1.0 / BACKDROP_H as f32, 0.7, 0.0]);

        // 2) Multi-pass frost -> srv_frost (silky Apple interior)
        self.run_blur_pass(ctx, &self.srv_clear.clone(), &self.rtv_temp.clone(), [1.0 / BACKDROP_W as f32, 0.0, 2.2, 0.0]);
        self.run_blur_pass(ctx, &self.srv_temp.clone(), &self.rtv_frost.clone(), [0.0, 1.0 / BACKDROP_H as f32, 2.2, 0.0]);
        self.run_blur_pass(ctx, &self.srv_frost.clone(), &self.rtv_temp.clone(), [1.0 / BACKDROP_W as f32, 0.0, 3.6, 0.0]);
        self.run_blur_pass(ctx, &self.srv_temp.clone(), &self.rtv_frost.clone(), [0.0, 1.0 / BACKDROP_H as f32, 3.6, 0.0]);

        unsafe {
            let empty: [Option<ID3D11ShaderResourceView>; 1] = [None];
            ctx.PSSetShaderResources(0, Some(&empty));
            ctx.OMSetRenderTargets(None, None);
        }
        let _ = (&self.tex_temp, &self.tex_clear, &self.tex_frost);
    }

    fn run_blur_pass(
        &self,
        ctx: &ID3D11DeviceContext,
        src: &ID3D11ShaderResourceView,
        dst: &ID3D11RenderTargetView,
        texel_dir: [f32; 4],
    ) {
        let params = BlurParams { texel_dir };
        unsafe {
            ctx.OMSetRenderTargets(None, None);
            let empty: [Option<ID3D11ShaderResourceView>; 1] = [None];
            ctx.PSSetShaderResources(0, Some(&empty));
            ctx.UpdateSubresource(&self.cb_blur, 0, None, &params as *const _ as *const c_void, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(dst.clone())]), None);
            ctx.PSSetShaderResources(0, Some(&[Some(src.clone())]));
            ctx.Draw(3, 0);
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "reads both blur textures on WARP with synthetic wallpaper and live frames"]
fn software_backdrop_switches() -> Result<()> {
    use crate::dcomp::DCompContext;
    use windows::Win32::Graphics::Direct3D11::*;
    let rect = SharedBackdropRect::default();
    let solid = |v: u8| vec![v; (BACKDROP_W * BACKDROP_H * 4) as usize];
    let capture = BackdropCaptureThread::new(0, rect, solid(32));
    let check = |d: &DCompContext, gpu: &mut BackdropGpuPipeline, value: u8| -> Result<()> {
        gpu.update_and_blur(&d.d3d_ctx, &capture);
        assert!(!capture.has_update(gpu));
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            gpu.tex_clear.GetDesc(&mut desc);
            desc.BindFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            d.d3d_device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.unwrap();
            for texture in [&gpu.tex_clear, &gpu.tex_frost] {
                d.d3d_ctx.CopyResource(&staging, texture);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                d.d3d_ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let valid = (0..BACKDROP_H).all(|row| {
                    let start = mapped.pData.cast::<u8>().add((row * mapped.RowPitch) as usize);
                    std::slice::from_raw_parts(start, BACKDROP_W as usize * 4)
                        .chunks_exact(4)
                        .all(|p| p == [value, value, value, 255])
                });
                d.d3d_ctx.Unmap(&staging, 0);
                assert!(valid, "stale blur texture, expected {value}");
            }
        }
        Ok(())
    };
    {
        let d = DCompContext::software(760, 340, 1.)?;
        let mut gpu = BackdropGpuPipeline::new(&d.d3d_device, &capture)?;
        check(&d, &mut gpu, 32)?;
        assert_eq!(gpu.scratch_bgra.capacity(), 0);
        *capture.wallpaper_bgra.lock().unwrap() = (3, solid(95));
        check(&d, &mut gpu, 95)?;
        *capture.latest_bgra.lock().unwrap() = (4, solid(183));
        capture.set_source(magnifier_source(0, 0, 824, 404, [1920, 1080]));
        capture.thread_id.store(1, Ordering::Release);
        capture.recent_frame.store(true, Ordering::Release);
        capture.rect.enabled.store(true, Ordering::Release);
        check(&d, &mut gpu, 183)?;
        capture.set_source(magnifier_source(0, 0, 1978, 970, [1920, 1080]));
        assert!(!capture.is_live_working());
        check(&d, &mut gpu, 95)?;
        capture.thread_id.store(0, Ordering::Release);
    }
    let d = DCompContext::software(760, 340, 1.)?;
    let mut gpu = BackdropGpuPipeline::new(&d.d3d_device, &capture)?;
    check(&d, &mut gpu, 95)?;
    assert_eq!(gpu.scratch_bgra.capacity(), 0);
    Ok(())
}

fn create_tex(
    device: &ID3D11Device,
    render_target: bool,
    initial: Option<&[u8]>,
) -> Result<(
    ID3D11Texture2D,
    Option<ID3D11RenderTargetView>,
    ID3D11ShaderResourceView,
)> {
    let bind = if render_target {
        (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32
    } else {
        D3D11_BIND_SHADER_RESOURCE.0 as u32
    };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: BACKDROP_W,
        Height: BACKDROP_H,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind,
        ..Default::default()
    };
    let init_data = initial.map(|bytes| D3D11_SUBRESOURCE_DATA {
        pSysMem: bytes.as_ptr() as *const c_void,
        SysMemPitch: BACKDROP_W * 4,
        SysMemSlicePitch: 0,
    });
    let mut tex = None;
    unsafe {
        device.CreateTexture2D(
            &desc,
            init_data.as_ref().map(|d| d as *const D3D11_SUBRESOURCE_DATA),
            Some(&mut tex),
        )?;
    }
    let tex = tex.ok_or_else(|| anyhow::anyhow!("CreateTexture2D failed"))?;

    let mut srv = None;
    unsafe { device.CreateShaderResourceView(&tex, None, Some(&mut srv))? };
    let srv = srv.ok_or_else(|| anyhow::anyhow!("CreateShaderResourceView failed"))?;

    let rtv = if render_target {
        let mut r = None;
        unsafe { device.CreateRenderTargetView(&tex, None, Some(&mut r))? };
        Some(r.ok_or_else(|| anyhow::anyhow!("CreateRenderTargetView failed"))?)
    } else {
        None
    };

    let _ = (D3D11_USAGE_IMMUTABLE, WPARAM(0), LPARAM(0));
    Ok((tex, rtv, srv))
}

pub fn compile_shader(source: &str, target: &str) -> Result<windows::Win32::Graphics::Direct3D::ID3DBlob> {
    let mut target_nul = target.as_bytes().to_vec();
    target_nul.push(0);
    let mut code = None;
    let mut err = None;
    let hr = unsafe {
        D3DCompile(
            source.as_ptr() as *const c_void,
            source.len(),
            PCSTR::null(),
            None,
            None,
            s!("main"),
            PCSTR(target_nul.as_ptr()),
            0,
            0,
            &mut code,
            Some(&mut err),
        )
    };
    if let Err(e) = hr {
        let msg = err
            .map(|b| unsafe {
                std::str::from_utf8(std::slice::from_raw_parts(
                    b.GetBufferPointer() as *const u8,
                    b.GetBufferSize(),
                ))
                .unwrap_or("unknown hlsl error")
                .to_string()
            })
            .unwrap_or_else(|| e.to_string());
        anyhow::bail!("HLSL compile error ({target}): {msg}");
    }
    code.ok_or_else(|| anyhow::anyhow!("D3DCompile succeeded with empty blob"))
}

/// Decode on the wallpaper worker. Sample only the top band, without a second full RGBA buffer.
fn build_wallpaper_fallback(
    mon_w: i32,
    mon_h: i32,
    stage_left_rel: i32,
    stage_top_rel: i32,
    stage_w_phys: i32,
    stage_h_phys: i32,
) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; (BACKDROP_W * BACKDROP_H * 4) as usize];
    let mut path_buf = [0u16; 512];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path_buf.len() as u32,
            Some(path_buf.as_mut_ptr() as *mut c_void),
            Default::default(),
        )
    };
    if ok.is_ok() {
        let len = path_buf.iter().position(|&c| c == 0).unwrap_or(0);
        if len > 0 {
            let path = String::from_utf16_lossy(&path_buf[..len]);
            use image::GenericImageView;
            let mut reader = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(96 * 1024 * 1024);
            reader.limits(limits);
            if let Ok(img) = reader.decode() {
                let (iw, ih) = img.dimensions();
                if iw > 4 && ih > 4 && mon_w > 0 && mon_h > 0 {
                    // Cover-fit wallpaper to monitor dimensions, then sample stage overscan rect
                    let scale = (mon_w as f32 / iw as f32).max(mon_h as f32 / ih as f32);
                    let scaled_w = iw as f32 * scale;
                    let scaled_h = ih as f32 * scale;
                    let off_x = (scaled_w - mon_w as f32) * 0.5;
                    let off_y = (scaled_h - mon_h as f32) * 0.5;

                    for y in 0..BACKDROP_H {
                        let wy = stage_top_rel as f32 + (y as f32 / BACKDROP_H as f32) * stage_h_phys as f32;
                        let sy = (((wy + off_y) / scale) as u32).min(ih - 1);
                        for x in 0..BACKDROP_W {
                            let wx = stage_left_rel as f32 + (x as f32 / BACKDROP_W as f32) * stage_w_phys as f32;
                            let sx = (((wx + off_x) / scale) as u32).min(iw - 1);
                            let px = img.get_pixel(sx, sy);
                            let o = ((y * BACKDROP_W + x) * 4) as usize;
                            buf[o] = px[2];
                            buf[o + 1] = px[1];
                            buf[o + 2] = px[0];
                            buf[o + 3] = 255;
                        }
                    }
                    return Some(buf);
                }
            }
        }
    }

    None
}

pub fn initial_background() -> Vec<u8> {
    let mut buf = vec![0u8; (BACKDROP_W * BACKDROP_H * 4) as usize];
    for y in 0..BACKDROP_H {
        let fy = y as f32 / BACKDROP_H as f32;
        for x in 0..BACKDROP_W {
            let fx = x as f32 / BACKDROP_W as f32;
            let wave = ((fx * 4.5 + fy * 1.8).sin() * 0.5 + 0.5) * 0.45;
            let r = (24.0 + fx * 62.0 + wave * 75.0).clamp(0.0, 255.0) as u8;
            let g = (48.0 + (1.0 - fy) * 72.0 + wave * 45.0).clamp(0.0, 255.0) as u8;
            let b = (98.0 + (1.0 - fx) * 95.0 + fy * 30.0).clamp(0.0, 255.0) as u8;
            let o = ((y * BACKDROP_W + x) * 4) as usize;
            buf[o] = b;
            buf[o + 1] = g;
            buf[o + 2] = r;
            buf[o + 3] = 255;
        }
    }
    buf
}
