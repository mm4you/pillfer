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
use windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameReference};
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
use windows_future::{AsyncStatus, IAsyncAction, IAsyncOperation};

#[derive(Default)]
pub struct Booth {
    pub view: View,
    camera: Option<Camera>,
    failed_while_closed: bool,
    save: Option<Receiver<Result<PathBuf>>>,
}

impl Booth {
    pub fn saved_path(&self) -> Option<&Path> {
        if self.view.phase == Phase::Saved { self.view.saved.as_deref() } else { None }
    }

    // Returning to a saved photo should not activate the webcam. Only retain the
    // path across tab changes, never the preview pixels or camera handles.
    pub fn enter(&mut self) {
        if self.view.phase == Phase::Off && !self.restore() {
            self.open();
        }
    }

    // Expanding the island can implicitly reveal the camera tab. Only explicit
    // camera actions may start a capture session.
    pub fn restore(&mut self) -> bool {
        if self.view.phase != Phase::Off { return false; }
        if self.save.is_some() {
            self.view.phase = Phase::Saving;
        } else if std::mem::take(&mut self.failed_while_closed) {
            self.view.phase = Phase::SaveFailed;
        } else if self.view.saved.is_some() {
            self.view.phase = Phase::Saved;
        } else {
            return false;
        }
        true
    }

    pub fn open(&mut self) {
        if self.camera.is_some() || self.save.is_some() {
            return;
        }
        self.view.open_failed = false;
        self.view.frame = None;
        self.view.phase = match Camera::start(self.view.filter) {
            Ok(session) => {
                self.camera = Some(session);
                Phase::Starting
            }
            Err(err) => {
                tracing::warn!("Camera initialization failed: {err}");
                failure_phase(&err)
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
        self.view.open_failed = false;
        self.view.phase = Phase::Off;
    }

    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.save {
            match rx.try_recv() {
                Err(crossbeam_channel::TryRecvError::Empty) => return false,
                result => {
                    self.save = None;
                    let phase = if let Ok(Ok(path)) = result {
                        self.view.saved = Some(path);
                        Phase::Saved
                    } else {
                        Phase::SaveFailed
                    };
                    if self.view.phase == Phase::Saving {
                        self.view.phase = phase;
                    } else {
                        self.failed_while_closed = phase == Phase::SaveFailed;
                    }
                    return true;
                }
            }
        }
        let Some(camera) = &mut self.camera else {
            return false;
        };
        if let Some(session) = &mut camera.session {
            if let Err(err) = session.advance() {
                tracing::warn!("Camera session failed: {err:#}");
                self.close();
                self.view.phase = failure_phase(&err);
                return true;
            }
        }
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

fn failure_phase(error: &anyhow::Error) -> Phase {
    if error
        .downcast_ref::<windows_core::Error>()
        .is_some_and(|e| e.code().0 as u32 == 0x80070005)
    {
        Phase::AccessDenied
    } else {
        Phase::Unavailable
    }
}

struct Camera {
    session: Option<Session>,
    frames: Receiver<Arc<Frame>>,
    filter: Arc<AtomicU8>,
    stop: Sender<()>,
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

// Keep capture, reader and all async operations on the UI STA. Polling never
// waits for consent or a driver. Only agile frame references go to the worker.
enum Stage {
    Init(IAsyncAction),
    Create(IAsyncOperation<MediaFrameReader>),
    Start(
        MediaFrameReader,
        IAsyncOperation<MediaFrameReaderStartStatus>,
    ),
    Live(MediaFrameReader),
}
struct Session {
    capture: MediaCapture,
    stage: Stage,
    input: Sender<MediaFrameReference>,
    last: Instant,
}
impl Drop for Session {
    fn drop(&mut self) {
        match &self.stage {
            Stage::Init(op) => {
                let _ = op.Cancel();
            }
            Stage::Create(op) => {
                let _ = op.Cancel();
            }
            Stage::Start(reader, op) => {
                let _ = op.Cancel();
                let _ = reader.Close();
            }
            Stage::Live(reader) => {
                let _ = reader.Close();
            }
        }
        let _ = self.capture.Close();
    }
}
impl Session {
    fn advance(&mut self) -> Result<()> {
        let next = match &self.stage {
            Stage::Init(op) if op.Status()? != AsyncStatus::Started => {
                op.GetResults()?;
                Stage::Create(create_reader(&self.capture)?)
            }
            Stage::Create(op) if op.Status()? != AsyncStatus::Started => {
                let reader = op.GetResults()?;
                reader.SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime)?;
                let start = reader.StartAsync()?;
                Stage::Start(reader, start)
            }
            Stage::Start(reader, op) if op.Status()? != AsyncStatus::Started => {
                let status = op.GetResults()?;
                ensure!(
                    status == MediaFrameReaderStartStatus::Success,
                    "Camera start status {status:?}"
                );
                Stage::Live(reader.clone())
            }
            Stage::Live(reader) => {
                if !self.input.is_full() && self.last.elapsed() >= Duration::from_millis(40) {
                    match reader.TryAcquireLatestFrame() {
                        Ok(frame) => {
                            let _ = self.input.try_send(frame);
                            self.last = Instant::now();
                        }
                        Err(err) if err.code().0 as u32 == 0x80070005 => return Err(err.into()),
                        Err(_) => ensure!(
                            self.last.elapsed() < Duration::from_secs(5),
                            "No video frames"
                        ),
                    }
                }
                return Ok(());
            }
            _ => {
                ensure!(
                    self.last.elapsed() < Duration::from_secs(30),
                    "Camera timed out"
                );
                return Ok(());
            }
        };
        self.stage = next;
        self.last = Instant::now();
        Ok(())
    }
}
impl Camera {
    fn start(initial: Filter) -> Result<Self> {
        // Begin the permission request on the UI apartment. Never wait there.
        let capture = MediaCapture::new()?;
        let settings = MediaCaptureInitializationSettings::new()?;
        settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        settings.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly)?;
        settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        let (input, raw) = bounded::<MediaFrameReference>(1);
        let session = Session {
            stage: Stage::Init(capture.InitializeWithSettingsAsync(&settings)?),
            capture,
            input,
            last: Instant::now(),
        };
        let (stop, stopped) = bounded(1);
        let (tx, frames) = bounded(1);
        let filter = Arc::new(AtomicU8::new(initial as u8));
        let selector = filter.clone();
        std::thread::Builder::new()
            .name("pillfer-photo-filter".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    return;
                }
                loop {
                    let reference = crossbeam_channel::select_biased! {
                        recv(stopped)->_=>break,
                        recv(raw)->value=>match value {Ok(v)=>v,Err(_)=>break},
                    };
                    if !tx.is_full() {
                        let selected = Filter::ALL[selector.load(Ordering::Relaxed) as usize];
                        let result = (|| -> Result<Frame> {
                            let bitmap = reference.VideoMediaFrame()?.SoftwareBitmap()?;
                            let frame = read_frame(&bitmap, selected);
                            let _ = bitmap.Close();
                            frame
                        })();
                        match result {
                            Ok(frame) => {
                                let _ = tx.try_send(Arc::new(frame));
                            }
                            Err(err) => {
                                tracing::warn!("Camera frame failed: {err}");
                                let _ = reference.Close();
                                break;
                            }
                        }
                    }
                    let _ = reference.Close();
                }
                drop(raw);
                unsafe {
                    CoUninitialize();
                }
            })?;
        Ok(Self {
            session: Some(session),
            frames,
            filter,
            stop,
        })
    }
}
fn create_reader(camera: &MediaCapture) -> Result<IAsyncOperation<MediaFrameReader>> {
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
    Ok(camera.CreateFrameReaderWithSubtypeAndSizeAsync(
        &source,
        &MediaEncodingSubtypes::Bgra8()?,
        size,
    )?)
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
    fn camera_permission_is_distinct_from_wrong_thread() {
        for (code, phase) in [
            (0x80070005u32, Phase::AccessDenied),
            (0x8001010E, Phase::Unavailable),
        ] {
            let err = windows_core::Error::from_hresult(windows_core::HRESULT(code as i32));
            assert_eq!(failure_phase(&err.into()), phase);
        }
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
                session: None,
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
        let (saved, result) = bounded(1);
        booth.save = Some(result);
        booth.view.phase = Phase::Saving;
        let path = PathBuf::from("sample.png");
        saved.send(Ok(path.clone())).unwrap();
        assert!(booth.poll());
        assert_eq!(booth.saved_path(), Some(path.as_path()));
        booth.close();
        assert!(booth.saved_path().is_none());
        assert_eq!(Arc::strong_count(&shown), 1);
        booth.enter();
        assert_eq!(booth.saved_path(), Some(path.as_path()));
        assert!(booth.camera.is_none() && booth.view.frame.is_none());
    }

    #[test]
    fn returning_during_or_after_save_never_restarts_camera() {
        for reopen_first in [false, true] {
            for success in [false, true] {
                let mut booth = Booth::default();
                let (saved, result) = bounded(1);
                assert!(!booth.restore());
                assert!(booth.camera.is_none());
                booth.save = Some(result);
                booth.view.phase = Phase::Saving;
                booth.close();
                if reopen_first {
                    assert!(booth.restore());
                    assert_eq!(booth.view.phase, Phase::Saving);
                }
                let path = PathBuf::from("sample.png");
                saved.send(if success { Ok(path.clone()) } else { Err(anyhow::anyhow!("full")) }).unwrap();
                assert!(booth.poll());
                if !reopen_first {
                    assert_eq!(booth.view.phase, Phase::Off);
                    booth.enter();
                }
                assert_eq!(booth.view.phase, if success { Phase::Saved } else { Phase::SaveFailed });
                assert_eq!(booth.saved_path(), success.then_some(path.as_path()));
                assert!(booth.camera.is_none() && booth.view.frame.is_none());
            }
        }
    }
}
