use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use island_core::{IslandCommand, booth::{FileAction, Filter, Frame, Phase, PhotoCopy, SavedPhoto, View}};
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
    recovery: Option<(Arc<Frame>, Instant)>,
    recovered_until: Option<Instant>,
    save: Option<Receiver<Result<SavedPhoto>>>,
    copy: CopyState,
}

#[derive(Default)]
enum CopyState {
    #[default]
    Idle,
    Pending(std::sync::mpsc::Receiver<FileAction>),
    Done(bool, Instant),
}

impl Booth {
    // A reply belongs only to this photo and this action. Leaving the view
    // drops the receiver without cancelling a clipboard write already requested.
    pub fn copy(&mut self, commands: &Sender<IslandCommand>, as_file: bool) {
        if matches!(self.copy, CopyState::Pending(_)) { return; }
        let photo = match (self.view.phase, as_file) {
            (Phase::Review | Phase::SaveFailed | Phase::Missing, false) => {
                let Some(frame) = &self.view.frame else { return };
                PhotoCopy::Image(frame.clone())
            }
            (Phase::Saved, true) => {
                let Some(path) = self.saved_photo() else { return };
                PhotoCopy::File(path.to_owned())
            }
            _ => return,
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.copy = CopyState::Pending(rx);
        let _ = commands.try_send(IslandCommand::CopyPhoto(photo, tx));
    }

    pub fn copy_feedback(&self) -> Option<bool> {
        match self.copy {
            CopyState::Done(ok, _) => Some(ok),
            _ => None,
        }
    }

    fn poll_copy(&mut self, now: Instant) -> bool {
        use std::sync::mpsc::TryRecvError;
        self.copy = match &self.copy {
            CopyState::Pending(reply) => match reply.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(FileAction::Missing) => {
                    self.photo_missing();
                    return true;
                }
                result => CopyState::Done(matches!(result, Ok(FileAction::Done)), now + Duration::from_millis(1800)),
            },
            CopyState::Done(_, until) if now >= *until => CopyState::Idle,
            _ => return false,
        };
        true
    }

    pub fn photo_missing(&mut self) {
        if self.view.phase != Phase::Saved { return; }
        self.copy = CopyState::Idle;
        self.view.saved = None;
        self.view.open_failed = false;
        self.view.phase = Phase::Missing;
    }

    #[cfg(test)]
    fn saved_path(&self) -> Option<&Path> {
        self.saved_photo().map(|photo| photo.path.as_path())
    }

    pub fn saved_photo(&self) -> Option<&SavedPhoto> {
        if self.view.phase == Phase::Saved { self.view.saved.as_ref() } else { None }
    }

    // Only an explicit Camera command may reveal an unsaved recovery frame.
    pub fn enter(&mut self) {
        if self.view.phase == Phase::Off && !self.restore() {
            self.open();
        } else {
            self.recover();
        }
    }

    // Expanding the island can implicitly reveal the camera tab. Only explicit
    // camera actions may start a capture session.
    pub fn restore(&mut self) -> bool {
        if self.view.phase != Phase::Off { return false; }
        self.update_recovery(Instant::now());
        if self.save.is_some() {
            self.view.phase = Phase::Saving;
        } else if self.recovery.is_some() {
            self.failed_while_closed = false;
            self.view.phase = Phase::Recoverable;
            self.update_recovery(Instant::now());
        } else if std::mem::take(&mut self.failed_while_closed) {
            self.view.phase = Phase::SaveFailed;
        } else if self.view.saved.is_some() {
            self.view.phase = Phase::Saved;
        } else {
            return false;
        }
        true
    }

    fn update_recovery(&mut self, now: Instant) -> bool {
        let Some((_, until)) = &self.recovery else { return false };
        if now >= *until {
            self.view.recovery_seconds = 0;
            self.recovery = None;
            if self.view.phase == Phase::Off && self.save.is_none() {
                self.failed_while_closed = true;
            }
            if self.view.phase == Phase::Recoverable {
                self.view.phase = Phase::SaveFailed;
                return true;
            }
        } else if self.view.phase == Phase::Recoverable {
            let left = (*until - now).as_secs_f32().ceil() as u8;
            return std::mem::replace(&mut self.view.recovery_seconds, left) != left;
        }
        false
    }

    pub fn recover(&mut self) {
        self.update_recovery(Instant::now());
        if self.view.phase == Phase::Recoverable && let Some((frame, deadline)) = self.recovery.take() {
            self.view.frame = Some(frame);
            self.recovered_until = Some(deadline);
            self.view.recovery_seconds = 0;
            self.view.phase = Phase::SaveFailed;
        }
    }

    pub fn interrupt(&mut self) {
        self.close();
        self.recovery = None;
    }

    pub fn hidden_failure(&self) -> bool {
        self.view.phase == Phase::Off && self.failed_while_closed
    }

    // Only the save that retained a frame on close can announce completion.
    // Locking the session drops recovery even if the writer is still running.
    pub fn saving_while_closed(&self) -> bool {
        self.view.phase == Phase::Off && self.save.is_some() && self.recovery.is_some()
    }

    pub fn hidden_photo(&self) -> Option<&SavedPhoto> {
        if self.view.phase != Phase::Off || self.save.is_some() || self.failed_while_closed {
            return None;
        }
        self.view.saved.as_ref()
    }

    pub fn open(&mut self) {
        if self.camera.is_some() || self.save.is_some() {
            return;
        }
        self.recovery = None;
        self.recovered_until = None;
        self.copy = CopyState::Idle;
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
        self.save_in(|| dirs::picture_dir().map(|dir| dir.join("Pillfer")));
    }

    fn save_in(&mut self, directory: impl FnOnce() -> Option<PathBuf> + Send + 'static) {
        if !matches!(self.view.phase, Phase::Review | Phase::SaveFailed | Phase::Missing) {
            return;
        }
        let Some(frame) = self.view.frame.clone() else {
            return;
        };
        self.copy = CopyState::Idle;
        let (tx, rx) = bounded(1);
        let worker = std::thread::Builder::new()
            .name("pillfer-save-photo".into())
            .spawn(move || {
                let result = directory()
                    .ok_or_else(|| anyhow::anyhow!("Pictures unavailable"))
                    .and_then(|dir| save_png(&dir, &frame));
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
        self.close_at(Instant::now());
    }

    fn close_at(&mut self, now: Instant) {
        // Keep one reference only for a requested save. A normal preview,
        // a successful save and the live stream never survive closing.
        let deadline = self.recovered_until.take().unwrap_or_else(|| now + Duration::from_secs(120));
        if matches!(self.view.phase, Phase::Saving | Phase::SaveFailed)
            && let Some(frame) = self.view.frame.take()
        {
            if now < deadline {
                self.recovery = Some((frame, deadline));
            } else if self.view.phase == Phase::SaveFailed {
                self.failed_while_closed = true;
            }
        }
        self.view.recovery_seconds = 0;
        self.copy = CopyState::Idle;
        self.camera = None;
        self.view.frame = None;
        self.view.open_failed = false;
        self.view.phase = Phase::Off;
    }

    pub fn poll(&mut self) -> bool {
        if self.recovery.is_some() && self.update_recovery(Instant::now()) {
            return true;
        }
        if !matches!(self.copy, CopyState::Idle) && self.poll_copy(Instant::now()) {
            return true;
        }
        if let Some(rx) = &self.save {
            match rx.try_recv() {
                Err(crossbeam_channel::TryRecvError::Empty) => return false,
                result => {
                    self.save = None;
                    let phase = if let Ok(Ok(path)) = result {
                        self.recovery = None;
                        self.recovered_until = None;
                        self.view.saved = Some(path);
                        Phase::Saved
                    } else if self.recovery.is_some() {
                        Phase::Recoverable
                    } else {
                        Phase::SaveFailed
                    };
                    if self.view.phase == Phase::Saving {
                        self.view.phase = phase;
                        if phase == Phase::Recoverable { self.update_recovery(Instant::now()); }
                    } else {
                        self.failed_while_closed = phase != Phase::Saved;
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

fn digest(file: &mut std::fs::File, limit: u64) -> std::io::Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut hash = Sha256::new();
    std::io::copy(&mut file.take(limit), &mut hash)?;
    Ok(hash.finalize().into())
}

// Only invoked on the launch or clipboard worker. Never send a different
// photo to the shell just because it occupies the same filename.
pub fn with_saved_photo(photo: &SavedPhoto, run: impl FnOnce() -> bool) -> FileAction {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let check = || -> std::io::Result<Option<std::fs::File>> {
        let meta = photo.path.symlink_metadata()?;
        if !meta.is_file() || meta.len() != photo.bytes {
            return Ok(None);
        }
        // Keep the file stable while handing off the path. Windows clipboard
        // consumers may still resolve a file path later, after this returns.
        let mut file = std::fs::OpenOptions::new().read(true)
            .share_mode(FILE_SHARE_READ).open(&photo.path)?;
        let sum = digest(&mut file, photo.bytes.saturating_add(1))?;
        Ok((sum == photo.sha256).then_some(file))
    };
    match check() {
        Ok(Some(_guard)) => FileAction::from(run()),
        Ok(None) => FileAction::Missing,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => FileAction::Missing,
        Err(_) => FileAction::Failed,
    }
}

fn save_png(dir: &Path, frame: &Frame) -> Result<SavedPhoto> {
    use image::ImageEncoder;
    use sha2::{Digest, Sha256};
    use std::io::{BufWriter, Write};

    // Fingerprint the encoded bytes in one pass, including partial writes.
    struct PngSink<'a> {
        file: &'a mut std::fs::File,
        hash: Sha256,
        bytes: u64,
    }
    impl Write for PngSink<'_> {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            let n = self.file.write(data)?;
            self.hash.update(&data[..n]);
            self.bytes += n as u64;
            Ok(n)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }

    std::fs::create_dir_all(dir)?;
    let prefix = format!("Pillfer-{}-", jiff::Zoned::now().strftime("%Y%m%d-%H%M%S"));
    let mut temp = tempfile::Builder::new()
        .prefix(&prefix)
        .tempfile_in(dir)?;
    let path = temp.path().with_extension("png");
    let mut sink = PngSink { file: temp.as_file_mut(), hash: Sha256::new(), bytes: 0 };
    {
        let mut output = BufWriter::new(&mut sink);
        image::codecs::png::PngEncoder::new(&mut output).write_image(
            &frame.rgba, frame.width, frame.height, image::ExtendedColorType::Rgba8,
        )?;
        output.flush()?;
    }
    let bytes = sink.bytes;
    let sha256 = sink.hash.finalize().into();
    temp.persist_noclobber(&path)?;
    Ok(SavedPhoto { path, bytes, sha256 })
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

// Camera buffers can have padding at the end of each row or run bottom-up.
// Validate both ends before allocating, including a possibly negative stride.
fn plane_rows(
    plane: windows::Graphics::Imaging::BitmapPlaneDescription,
    width: u32,
    height: u32,
    capacity: u32,
) -> Result<impl Iterator<Item = std::ops::Range<usize>>> {
    ensure!((1..=1280).contains(&width) && (1..=1280).contains(&height));
    ensure!(plane.Width == width as i32 && plane.Height == height as i32);
    let row_bytes = i64::from(width) * 4;
    let first = i64::from(plane.StartIndex);
    let stride = i64::from(plane.Stride);
    ensure!(stride.abs() >= row_bytes);
    let last = first + stride * i64::from(height - 1);
    ensure!(first.min(last) >= 0);
    let end = first.max(last) + row_bytes;
    ensure!(end <= i64::from(capacity) && end <= isize::MAX as i64);
    Ok((0..height).map(move |y| {
        let start = (first + stride * i64::from(y)) as usize;
        start..start + row_bytes as usize
    }))
}

fn read_locked_bgra(bitmap: &SoftwareBitmap, width: u32, height: u32) -> Result<Vec<u8>> {
    use windows::Graphics::Imaging::BitmapBufferAccessMode;
    use windows::Win32::System::WinRT::IMemoryBufferByteAccess;
    use windows_core::Interface;

    let lock = bitmap.LockBuffer(BitmapBufferAccessMode::Read)?;
    let result = (|| -> Result<Vec<u8>> {
        let plane = lock.GetPlaneDescription(0)?;
        let reference = lock.CreateReference()?;
        let access: IMemoryBufferByteAccess = reference.cast()?;
        let mut data = std::ptr::null_mut();
        let mut capacity = 0;
        // The lock, reference and COM interface stay alive through the copy.
        unsafe { access.GetBuffer(&mut data, &mut capacity)? };
        ensure!(!data.is_null());
        let rows = plane_rows(plane, width, height, capacity)?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in rows {
            // SAFETY: plane_rows checks every row against the locked allocation.
            // Only initialized BGRA pixels are read, never driver padding.
            let bytes = unsafe { std::slice::from_raw_parts(data.add(row.start), row.len()) };
            pixels.extend_from_slice(bytes);
        }
        Ok(pixels)
    })();
    lock.Close()?;
    result
}

fn copy_bgra(bitmap: &SoftwareBitmap, len: u32) -> Result<Vec<u8>> {
    let buffer = Buffer::Create(len)?;
    bitmap.CopyToBuffer(&buffer)?;
    let mut pixels = vec![0; len as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut pixels)?;
    Ok(pixels)
}

fn read_frame(bitmap: &SoftwareBitmap, filter: Filter) -> Result<Frame> {
    ensure!(bitmap.BitmapPixelFormat()? == windows::Graphics::Imaging::BitmapPixelFormat::Bgra8);
    let (width, height) = (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32);
    ensure!((1..=1280).contains(&width) && (1..=1280).contains(&height));
    // Some camera drivers expose only the WinRT copy path.
    let pixels = read_locked_bgra(bitmap, width, height)
        .or_else(|_| copy_bgra(bitmap, width * height * 4))?;
    Frame::from_bgra(width, height, pixels, filter)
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
    fn locked_rows_exclude_padding_and_reject_invalid_ranges() -> Result<()> {
        use windows::Graphics::Imaging::BitmapPlaneDescription;
        let plane = |start, stride| BitmapPlaneDescription {
            StartIndex: start, Width: 2, Height: 3, Stride: stride,
        };
        let rows = |start, stride| plane_rows(plane(start, stride), 2, 3, 36);
        assert_eq!(rows(4, 12)?.collect::<Vec<_>>(), [4..12, 16..24, 28..36]);
        assert_eq!(rows(28, -12)?.collect::<Vec<_>>(), [28..36, 16..24, 4..12]);
        for (start, stride) in [(0, 7), (27, -14), (5, 12), (-1, 8), (4, i32::MAX), (4, i32::MIN)] {
            assert!(rows(start, stride).is_err());
        }
        assert!(plane_rows(plane(0, 8), 2, 0, 36).is_err());
        assert!(plane_rows(plane(0, 8), 1, 3, 36).is_err());
        Ok(())
    }

    #[test]
    fn windows_bitmap_converts_and_copies_frames_without_a_camera() -> Result<()> {
        use windows::{Graphics::Imaging::BitmapPixelFormat, Storage::Streams::DataWriter};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        let result = (|| -> Result<()> {
            // Keep the bitmap cases in the same MTA. Recreating the MTA between
            // cases can crash on a subsequent call to a cached WinRT factory.
            let writer = DataWriter::new()?;
            writer.WriteBytes(&[10, 20, 30, 255, 40, 50, 60, 255])?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &writer.DetachBuffer()?,
                BitmapPixelFormat::Bgra8,
                2,
                1,
            )?;
            assert_eq!(read_locked_bgra(&bitmap, 2, 1)?, [10, 20, 30, 255, 40, 50, 60, 255]);
            let frame = read_frame(&bitmap, Filter::Original)?;
            bitmap.Close()?;
            assert_eq!(frame.rgba, [60, 50, 40, 255, 30, 20, 10, 255]);

            for (width, height) in [(1280, 720), (720, 1280)] {
                let len: u32 = width * height * 4;
                let writer = DataWriter::new()?;
                let mut source = vec![0u8; len as usize];
                for (i, pixel) in source.chunks_exact_mut(4).enumerate() {
                    pixel.copy_from_slice(&[i as u8, (i >> 8) as u8, (i >> 16) as u8, 255]);
                }
                writer.WriteBytes(&source)?;
                let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                    &writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, width as i32, height as i32,
                )?;
                for _ in 0..3 {
                    let pixels = read_locked_bgra(&bitmap, width, height)?;
                    assert!(pixels == source);
                    assert!(pixels == copy_bgra(&bitmap, len)?);
                }
                bitmap.Close()?;
            }
            Ok(())
        })();
        unsafe { CoUninitialize() };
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
            assert_eq!(image::open(file.path)?.to_rgba8().as_raw(), &frame.rgba);
        }
        assert_eq!(colors.len(), 6);
        assert_eq!(std::fs::read_dir(temp.path())?.count(), 6);
        Ok(())
    }

    #[test]
    fn photo_replaced_with_same_size_is_not_copied_or_opened() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let frame = Arc::new(Frame::from_bgra(2, 1, vec![12; 8], Filter::Pink).unwrap());
        let photo = save_png(dir.path(), &frame)?;
        let mut data = std::fs::read(&photo.path)?;
        let locked = std::fs::OpenOptions::new().read(true).share_mode(0).open(&photo.path)?;
        assert_eq!(with_saved_photo(&photo, || panic!("locked")), FileAction::Failed);
        drop(locked);
        assert_eq!(with_saved_photo(&photo, || {
            assert!(std::fs::write(&photo.path, b"overwrite").is_err());
            std::fs::read(&photo.path).unwrap() == data
        }), FileAction::Done);

        data[32] ^= 1;
        std::fs::write(&photo.path, &data)?;
        assert_eq!(with_saved_photo(&photo, || panic!("opened replacement")), FileAction::Missing);
        let mut booth = Booth::default();
        booth.view.phase = Phase::Saved;
        booth.view.saved = Some(photo.clone());
        booth.view.frame = Some(frame.clone());
        let (tx, rx) = bounded(1);
        booth.copy(&tx, true);
        let IslandCommand::CopyPhoto(PhotoCopy::File(request), reply) = rx.try_recv()? else { panic!() };
        reply.try_send(with_saved_photo(&request, || panic!("copied replacement")))?;
        assert!(booth.poll());
        assert_eq!(booth.view.phase, Phase::Missing);
        assert!(booth.view.saved.is_none());
        assert!(Arc::ptr_eq(booth.view.frame.as_ref().unwrap(), &frame));
        assert_eq!(std::fs::read(&photo.path)?, data);
        Ok(())
    }

    #[test]
    fn moved_photo_can_be_saved_again_only_while_preview_exists() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let frame = Arc::new(Frame::from_bgra(2, 1, vec![12; 8], Filter::Pink).unwrap());
        let mut booth = Booth::default();
        booth.view.phase = Phase::Saved;
        booth.view.frame = Some(frame.clone());
        let original = save_png(dir.path(), &frame)?;
        assert_eq!(with_saved_photo(&original, || false), FileAction::Failed);
        let moved = dir.path().join("Đã chuyển.png");
        std::fs::rename(&original.path, &moved)?;
        booth.view.saved = Some(original);
        let (tx, rx) = bounded(1);
        booth.copy(&tx, true);
        let IslandCommand::CopyPhoto(PhotoCopy::File(path), reply) = rx.try_recv()? else { panic!() };
        reply.try_send(with_saved_photo(&path, || panic!("copied a missing file")))?;
        assert!(booth.poll());
        assert_eq!(booth.view.phase, Phase::Missing);
        assert!(booth.saved_path().is_none());
        booth.copy(&tx, false);
        let IslandCommand::CopyPhoto(PhotoCopy::Image(image), stale) = rx.try_recv()? else { panic!() };
        assert!(Arc::ptr_eq(&image, &frame));
        let folder = dir.path().to_owned();
        booth.save_in(move || Some(folder));
        let started = Instant::now();
        while !booth.poll() {
            ensure!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(stale.try_send(FileAction::Done).is_err());
        let new = booth.saved_path().unwrap().to_owned();
        assert_ne!(new, path.path);
        for file in [&new, &moved] {
            assert_eq!(image::open(file)?.to_rgba8().as_raw(), &frame.rgba);
        }
        booth.close();
        booth.enter();
        std::fs::remove_file(new)?;
        booth.photo_missing();
        booth.save_in(|| panic!("no preview to save"));
        booth.copy(&tx, true);
        booth.copy(&tx, false);
        assert!(rx.is_empty() && booth.view.frame.is_none() && booth.camera.is_none());
        assert_eq!(booth.view.phase, Phase::Missing);
        booth.close();
        assert!(!booth.restore());
        Ok(())
    }

    #[test]
    fn photo_copy_follows_the_preview_and_saved_file_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Ảnh mẫu");
        let frame = Arc::new(Frame::from_bgra(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255], Filter::Warm).unwrap());
        let mut booth = Booth::default();
        booth.view.phase = Phase::Review;
        booth.view.frame = Some(frame.clone());
        let (tx, rx) = bounded(2);
        booth.copy(&tx, true);
        assert!(rx.is_empty());
        booth.copy(&tx, false);
        booth.copy(&tx, false);
        let IslandCommand::CopyPhoto(PhotoCopy::Image(image), late) = rx.try_recv()? else { panic!() };
        assert!(Arc::ptr_eq(&frame, &image) && rx.is_empty());
        drop(image);
        booth.save_in(move || Some(path));
        assert_eq!(booth.view.phase, Phase::Saving);
        assert!(late.try_send(FileAction::Done).is_err());
        let start = Instant::now();
        while !booth.poll() {
            ensure!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        let saved = booth.saved_path().unwrap().to_owned();
        assert_eq!(image::open(&saved)?.to_rgba8().as_raw(), &frame.rgba);
        assert_eq!(booth.copy_feedback(), None);
        booth.copy(&tx, false);
        assert!(rx.is_empty());
        booth.copy(&tx, true);
        let IslandCommand::CopyPhoto(PhotoCopy::File(file), reply) = rx.try_recv()? else { panic!() };
        assert_eq!(file.path, saved);
        reply.try_send(FileAction::Done)?;
        let now = Instant::now();
        assert!(booth.poll_copy(now));
        assert_eq!(booth.copy_feedback(), Some(true));
        assert!(booth.poll_copy(now + Duration::from_millis(1800)));
        assert_eq!(booth.copy_feedback(), None);
        booth.copy(&tx, true);
        let IslandCommand::CopyPhoto(_, stale) = rx.try_recv()? else { panic!() };
        booth.close();
        booth.enter();
        assert!(stale.try_send(FileAction::Done).is_err());
        assert!(booth.camera.is_none() && booth.view.frame.is_none());
        assert_eq!(booth.saved_path(), Some(saved.as_path()));
        drop(rx);
        booth.copy(&tx, true);
        assert!(booth.poll());
        assert_eq!(booth.copy_feedback(), Some(false));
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
        saved.send(Ok(SavedPhoto { path: path.clone(), bytes: 0, sha256: [0; 32] })).unwrap();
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
    fn failed_save_after_close_keeps_one_private_retry_without_restarting_capture() -> Result<()> {
        fn finish(booth: &mut Booth) -> Result<()> {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !booth.poll() {
                ensure!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(())
        }
        for reopen_first in [false, true] {
            let dir = tempfile::tempdir()?;
            let blocked = dir.path().join("not-a-directory");
            std::fs::write(&blocked, b"keep")?;
            let frame = Arc::new(Frame::from_bgra(5, 3, (0..60).collect(), Filter::Warm).unwrap());
            let mut booth = Booth::default();
            booth.view.phase = Phase::Review;
            booth.view.frame = Some(frame.clone());
            booth.save_in(move || Some(blocked));
            booth.close();
            if reopen_first {
                assert!(booth.restore());
                assert_eq!(booth.view.phase, Phase::Saving);
            }
            finish(&mut booth)?;
            assert_eq!(booth.hidden_failure(), !reopen_first);
            assert!(booth.hidden_photo().is_none());
            if !reopen_first { assert!(booth.restore()); }
            assert_eq!(booth.view.phase, Phase::Recoverable);
            assert!(booth.camera.is_none() && booth.view.frame.is_none());
            booth.recover();
            assert!(Arc::ptr_eq(booth.view.frame.as_ref().unwrap(), &frame));
            assert!(booth.recovery.is_none());
            let folder = dir.path().to_owned();
            booth.save_in(move || Some(folder));
            booth.close();
            assert!(booth.saving_while_closed() && booth.hidden_photo().is_none());
            finish(&mut booth)?;
            assert!(!booth.hidden_failure() && booth.recovery.is_none());
            assert!(!booth.saving_while_closed());
            assert_eq!(with_saved_photo(booth.hidden_photo().unwrap(), || true), FileAction::Done);
            booth.enter();
            assert!(booth.hidden_photo().is_none());
            assert_eq!(booth.view.phase, Phase::Saved);
            assert!(booth.camera.is_none() && booth.view.frame.is_none());
            assert_eq!(image::open(booth.saved_path().unwrap())?.to_rgba8().as_raw(), &frame.rgba);
            assert_eq!(std::fs::read(dir.path().join("not-a-directory"))?, b"keep");
        }
        Ok(())
    }

    #[test]
    fn camera_recovery_expires_and_session_lock_discards_it() {
        let mut booth = Booth::default();
        for phase in [Phase::Live, Phase::Review, Phase::Saved, Phase::SaveFailed] {
            booth.view.phase = phase;
            booth.view.frame = Some(Arc::new(Frame::from_bgra(1,1,vec![42;4], Filter::Original).unwrap()));
            booth.close();
            assert_eq!(booth.recovery.is_some(), phase == Phase::SaveFailed);
        }
        let deadline = booth.recovery.as_ref().unwrap().1;
        assert!(booth.restore());
        booth.close();
        assert_eq!(booth.recovery.as_ref().unwrap().1, deadline);
        assert!(booth.restore());
        assert_eq!(booth.view.recovery_seconds, 120);
        assert!(booth.update_recovery(deadline - Duration::from_millis(1001)));
        assert_eq!(booth.view.recovery_seconds, 2);
        assert!(booth.update_recovery(deadline - Duration::from_millis(1)));
        assert_eq!(booth.view.recovery_seconds, 1);
        assert!(booth.update_recovery(deadline));
        booth.recover();
        assert!(booth.view.frame.is_none() && booth.recovery.is_none());
        assert_eq!(booth.view.phase, Phase::SaveFailed);
        booth.view.frame = Some(Arc::new(Frame::from_bgra(1,1,vec![42;4], Filter::Original).unwrap()));
        booth.close();
        booth.enter();
        assert!(booth.view.frame.is_some() && booth.camera.is_none());
        booth.interrupt();
        assert!(booth.view.frame.is_none() && booth.recovery.is_none());
    }

    #[test]
    fn reopening_failed_photo_does_not_extend_recovery_deadline() {
        let mut booth = Booth::default();
        let frame = Arc::new(Frame::from_bgra(1, 1, vec![42; 4], Filter::Original).unwrap());
        booth.view.phase = Phase::SaveFailed;
        booth.view.frame = Some(frame.clone());
        let start = Instant::now();
        let deadline = start + Duration::from_secs(120);
        booth.close_at(start);

        for remaining in [60, 1] {
            assert!(booth.restore());
            booth.recover();
            assert!(Arc::ptr_eq(booth.view.frame.as_ref().unwrap(), &frame));
            booth.close_at(deadline - Duration::from_secs(remaining));
            assert_eq!(booth.recovery.as_ref().unwrap().1, deadline);
        }

        assert!(booth.restore());
        booth.recover();
        booth.close_at(deadline);
        assert!(booth.recovery.is_none());
        assert!(booth.view.frame.is_none());
        assert_eq!(Arc::strong_count(&frame), 1);
        booth.enter();
        assert_eq!(booth.view.phase, Phase::SaveFailed);
        assert!(booth.camera.is_none());
    }

    #[test]
    fn closing_an_expired_retry_releases_the_view_while_save_finishes() {
        for success in [false, true] {
            let frame = Arc::new(Frame::from_bgra(1, 1, vec![42; 4], Filter::Original).unwrap());
            let (saved, result) = bounded(1);
            let deadline = Instant::now() + Duration::from_secs(1);
            let mut booth = Booth {
                view: View { phase: Phase::Saving, frame: Some(frame.clone()), ..Default::default() },
                recovered_until: Some(deadline),
                save: Some(result),
                ..Default::default()
            };

            booth.close_at(deadline);
            assert!(booth.recovery.is_none());
            assert_eq!(Arc::strong_count(&frame), 1);
            assert!(booth.save.is_some());
            assert!(booth.restore());
            assert_eq!(booth.view.phase, Phase::Saving);
            saved.send(if success {
                Ok(SavedPhoto { path: "sample.png".into(), bytes: 0, sha256: [0; 32] })
            } else {
                Err(anyhow::anyhow!("disk full"))
            }).unwrap();
            assert!(booth.poll());
            assert_eq!(booth.view.phase, if success { Phase::Saved } else { Phase::SaveFailed });
            assert!(booth.view.frame.is_none() && booth.camera.is_none());
        }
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
                booth.view.frame = Some(Arc::new(Frame::from_bgra(1,1,vec![42;4], Filter::Original).unwrap()));
                booth.close();
                assert!(booth.saving_while_closed());
                booth.interrupt();
                assert!(!booth.saving_while_closed());
                if reopen_first {
                    assert!(booth.restore());
                    assert_eq!(booth.view.phase, Phase::Saving);
                }
                let path = PathBuf::from("sample.png");
                saved.send(if success { Ok(SavedPhoto { path: path.clone(), bytes: 0, sha256: [0; 32] }) } else { Err(anyhow::anyhow!("full")) }).unwrap();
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
