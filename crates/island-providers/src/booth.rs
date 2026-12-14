use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use island_core::booth::{Filter, Frame, Phase, View};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Graphics::Imaging::{BitmapSize, SoftwareBitmap},
    Media::{
        Capture::{
            Frames::{
                MediaFrameReaderAcquisitionMode, MediaFrameReaderStartStatus, MediaFrameSourceKind,
            },
            MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
            MediaCaptureSharingMode, MediaStreamType, StreamingCaptureMode,
        },
        MediaProperties::MediaEncodingSubtypes,
    },
    Storage::Streams::{Buffer, DataReader},
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
};
use windows_core::AgileReference;

#[derive(Default)]
pub struct Booth {
    pub view: View,
    camera: Option<Camera>,
    save: Option<Receiver<Result<PathBuf>>>,
}

impl Booth {
    pub fn open(&mut self) {
        if self.camera.is_some() || self.save.is_some() {
            return;
        }
        self.view.frame = None;
        self.view.phase = match Camera::start(self.view.filter) {
            Ok(session) => {
                self.camera = Some(session);
                Phase::Starting
            }
            Err(err) => {
                tracing::warn!("Camera initialization failed: {err}");
                Phase::Unavailable
            }
        };
    }

    pub fn choose(&mut self, index: u8) {
        if let (Some(camera), Some(filter)) = (&self.camera, Filter::ALL.get(index as usize)) {
            self.view.filter = *filter;
            camera.filter.store(index, Ordering::Relaxed);
        }
    }

    pub fn shoot(&mut self) {
        if self.view.can_shoot() {
            self.camera = None;
            self.view.phase = Phase::Review;
        }
    }

    pub fn save(&mut self) {
        if !matches!(self.view.phase, Phase::Review | Phase::SaveFailed) {
            return;
        }
        let Some(frame) = self.view.frame.clone() else {
            return;
        };
        let (tx, rx) = bounded(1);
        let worker = std::thread::Builder::new()
            .name("pillfer-save-photo".into())
            .spawn(move || {
                let result = dirs::picture_dir()
                    .ok_or_else(|| anyhow::anyhow!("Pictures unavailable"))
                    .and_then(|dir| save_png(&dir.join("Pillfer"), &frame));
                let _ = tx.send(result);
            });
        if worker.is_ok() {
            self.view.phase = Phase::Saving;
            self.save = Some(rx);
        } else {
            self.view.phase = Phase::SaveFailed;
        }
    }

    pub fn close(&mut self) {
        self.camera = None;
        self.view.frame = None;
        self.view.phase = Phase::Off;
    }

    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.save {
            match rx.try_recv() {
                Err(crossbeam_channel::TryRecvError::Empty) => return false,
                result => {
                    self.save = None;
                    if self.view.phase == Phase::Saving {
                        self.view.phase = if matches!(result, Ok(Ok(_))) {
                            Phase::Saved
                        } else {
                            Phase::SaveFailed
                        };
                    }
                    return true;
                }
            }
        }
        let Some(camera) = &self.camera else {
            return false;
        };
        match camera.frames.try_recv() {
            Ok(frame) if frame.filter == self.view.filter => {
                self.view.frame = Some(frame);
                self.view.phase = Phase::Live;
                true
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                self.close();
                self.view.phase = Phase::Unavailable;
                true
            }
            _ => false,
        }
    }
}

fn save_png(dir: &Path, frame: &Frame) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::Builder::new()
        .prefix("Pillfer-")
        .tempfile_in(dir)?;
    image::write_buffer_with_format(
        &mut temp,
        &frame.rgba,
        frame.width,
        frame.height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )?;
    let path = temp.path().with_extension("png");
    temp.persist_noclobber(&path)?;
    Ok(path)
}

struct Camera {
    frames: Receiver<Arc<Frame>>,
    filter: Arc<AtomicU8>,
    stop: Sender<()>,
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

// A permission dialog or camera driver can stay pending after the panel closes.
// Cancel on the camera thread, never from the UI message pump.
fn wait_for_camera<T>(
    stop: &Receiver<()>,
    ready: &Receiver<windows_core::Result<T>>,
    cancel: impl FnOnce(),
) -> Result<T> {
    crossbeam_channel::select_biased! {
        recv(stop) -> _ => { cancel(); anyhow::bail!("Camera closed") },
        recv(ready) -> result => Ok(result??),
        default(Duration::from_secs(30)) => { cancel(); anyhow::bail!("Camera timed out") },
    }
}

macro_rules! wait_camera {
    ($operation:expr, $stop:expr) => {{
        let operation = $operation;
        let (tx, rx) = bounded(1);
        operation.when(move |value| {
            let _ = tx.try_send(value);
        })?;
        wait_for_camera($stop, &rx, || {
            let _ = operation.Cancel();
        })
    }};
}

impl Camera {
    fn start(initial: Filter) -> Result<Self> {
        // Begin the permission request on the UI apartment. Never wait there.
        let capture = MediaCapture::new()?;
        let settings = MediaCaptureInitializationSettings::new()?;
        settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        settings.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly)?;
        settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        let reference = AgileReference::new(&capture)?;
        let init = capture.InitializeWithSettingsAsync(&settings)?;
        let (stop, stopped) = bounded(1);
        let (tx, frames) = bounded(1);
        let filter = Arc::new(AtomicU8::new(initial as u8));
        let selector = filter.clone();
        std::thread::Builder::new()
            .name("pillfer-camera".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let result = (move || -> Result<()> {
                    let camera = reference.resolve()?;
                    let result = wait_camera!(init, &stopped).and_then(|_| {
                        if stopped.is_empty() {
                            stream(&camera, &stopped, &tx, &selector)
                        } else {
                            Ok(())
                        }
                    });
                    let _ = camera.Close();
                    result
                })();
                if let Err(err) = result {
                    tracing::warn!("Camera unavailable: {err}");
                }
                unsafe {
                    CoUninitialize();
                }
            })?;
        Ok(Self {
            frames,
            filter,
            stop,
        })
    }
}

fn stream(
    camera: &MediaCapture,
    stop: &Receiver<()>,
    tx: &Sender<Arc<Frame>>,
    filter: &AtomicU8,
) -> Result<()> {
    let sources = camera.FrameSources()?;
    let mut choice = None;
    for pair in &sources {
        let source = pair.Value()?;
        let info = source.Info()?;
        if info.SourceKind()? != MediaFrameSourceKind::Color {
            continue;
        }
        let kind = info.MediaStreamType()?;
        if kind == MediaStreamType::VideoPreview {
            choice = Some(source);
            break;
        }
        if kind == MediaStreamType::VideoRecord {
            choice = Some(source);
        }
    }
    let source = choice.ok_or_else(|| anyhow::anyhow!("No color camera"))?;
    let format = source.CurrentFormat()?.VideoFormat()?;
    let (w, h) = (format.Width()?, format.Height()?);
    ensure!(w > 0 && h > 0);
    let scale = 1.0f32
        .min(1280.0 / w.max(h) as f32)
        .min(720.0 / w.min(h) as f32);
    let size = BitmapSize {
        Width: (w as f32 * scale) as u32 & !1,
        Height: (h as f32 * scale) as u32 & !1,
    };
    let reader = wait_camera!(
        camera.CreateFrameReaderWithSubtypeAndSizeAsync(
            &source,
            &MediaEncodingSubtypes::Bgra8()?,
            size
        )?,
        stop
    )?;
    reader.SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime)?;
    ensure!(wait_camera!(reader.StartAsync()?, stop)? == MediaFrameReaderStartStatus::Success);
    let mut last = Instant::now();
    let result = (|| -> Result<()> {
        while stop.is_empty() {
            let begin = Instant::now();
            if !tx.is_full() {
                if let Ok(reference) = reader.TryAcquireLatestFrame() {
                    let bitmap = reference.VideoMediaFrame()?.SoftwareBitmap()?;
                    let selected = Filter::ALL[filter.load(Ordering::Relaxed) as usize];
                    let frame = read_frame(&bitmap, selected);
                    let _ = bitmap.Close();
                    let _ = reference.Close();
                    let _ = tx.try_send(Arc::new(frame?));
                    last = Instant::now();
                }
                ensure!(last.elapsed() < Duration::from_secs(5), "No video frames");
            }
            if stop
                .recv_timeout(Duration::from_millis(40).saturating_sub(begin.elapsed()))
                .is_ok()
            {
                break;
            }
        }
        Ok(())
    })();
    if let Ok(op) = reader.StopAsync() {
        let _ = op.join();
    }
    let _ = reader.Close();
    result
}

fn read_frame(bitmap: &SoftwareBitmap, filter: Filter) -> Result<Frame> {
    ensure!(bitmap.BitmapPixelFormat()? == windows::Graphics::Imaging::BitmapPixelFormat::Bgra8);
    let (width, height) = (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32);
    ensure!((1..=1280).contains(&width) && (1..=1280).contains(&height));
    let len = width * height * 4;
    let buffer = Buffer::Create(len)?;
    bitmap.CopyToBuffer(&buffer)?;
    let mut rgba = vec![0; len as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut rgba)?;
    Frame::from_bgra(width, height, rgba, filter)
        .ok_or_else(|| anyhow::anyhow!("Invalid camera buffer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_during_initialization_cancels_before_accepting_a_frame() {
        let (stop, stopped) = bounded(1);
        let (tx, rx) = bounded(1);
        stop.send(()).unwrap();
        tx.send(Ok(())).unwrap();
        let mut cancelled = false;
        assert!(wait_for_camera(&stopped, &rx, || cancelled = true).is_err());
        assert!(cancelled);
    }

    #[test]
    fn windows_bitmap_reads_bgra_and_mirrors_without_a_camera() -> Result<()> {
        use windows::{Graphics::Imaging::BitmapPixelFormat, Storage::Streams::DataWriter};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        let result = (|| -> Result<()> {
            let writer = DataWriter::new()?;
            writer.WriteBytes(&[10, 20, 30, 255, 40, 50, 60, 255])?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &writer.DetachBuffer()?,
                BitmapPixelFormat::Bgra8,
                2,
                1,
            )?;
            let frame = read_frame(&bitmap, Filter::Original)?;
            bitmap.Close()?;
            assert_eq!(frame.rgba, [60, 50, 40, 255, 30, 20, 10, 255]);
            Ok(())
        })();
        unsafe {
            CoUninitialize();
        }
        result
    }

    #[test]
    fn mirror_preserves_rows_and_png_matches_preview_for_every_filter() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut colors = std::collections::HashSet::new();
        for filter in Filter::ALL {
            let bgra = vec![1, 2, 3, 0, 80, 110, 150, 0, 50, 60, 70, 0, 100, 90, 80, 0];
            let frame = Frame::from_bgra(2, 2, bgra, filter).unwrap();
            let rgba = frame.rgba.as_slice();
            if filter == Filter::Original {
                assert_eq!(
                    rgba,
                    [
                        150, 110, 80, 255, 3, 2, 1, 255, 80, 90, 100, 255, 70, 60, 50, 255
                    ]
                );
            }
            if filter == Filter::Noir {
                assert!(rgba.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]));
            }
            colors.insert(rgba[..4].to_vec());
            let file = save_png(temp.path(), &frame)?;
            assert_eq!(image::open(file)?.to_rgba8().as_raw(), &frame.rgba);
        }
        assert_eq!(colors.len(), 6);
        assert_eq!(std::fs::read_dir(temp.path())?.count(), 6);
        Ok(())
    }

    #[test]
    fn stale_frames_cannot_be_saved_and_shutter_releases_camera() {
        let (stop, stopped) = bounded(1);
        let (tx, frames) = bounded(1);
        let mut booth = Booth {
            camera: Some(Camera {
                stop,
                frames,
                filter: Arc::new(AtomicU8::new(0)),
            }),
            ..Default::default()
        };
        let frame = |filter| Arc::new(Frame::from_bgra(1, 1, vec![1, 2, 3, 255], filter).unwrap());
        tx.send(frame(Filter::Original)).unwrap();
        assert!(booth.poll());
        booth.choose(Filter::Warm as u8);
        booth.shoot();
        assert_eq!(booth.view.phase, Phase::Live);
        tx.send(frame(Filter::Original)).unwrap();
        assert!(!booth.poll());
        let shown = frame(Filter::Warm);
        tx.send(shown.clone()).unwrap();
        assert!(booth.poll());
        booth.shoot();
        assert!(stopped.try_recv().is_ok());
        assert_eq!(booth.view.phase, Phase::Review);
        assert!(Arc::ptr_eq(&shown, booth.view.frame.as_ref().unwrap()));
        booth.close();
        assert_eq!(Arc::strong_count(&shown), 1);
    }
}
