use anyhow::{Result, ensure};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use image::{GenericImageView, ImageDecoder, Rgb, RgbaImage, codecs::bmp::BmpDecoder};
use island_core::{ClipImage, ClipPixels};
use sha2::{Digest, Sha256};
use island_core::{ClipEntry, IslandEvent};
#[cfg(test)]
use std::borrow::Cow;
use std::{
    io::{Cursor, Read, Write},
    sync::Arc,
};
use windows::Win32::Foundation::{GlobalFree, HWND};
use windows::Win32::System::{DataExchange::AddClipboardFormatListener, Memory::GlobalSize};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const MAX_CLIPS: usize = 18;

struct Owner(HWND);
impl Owner {
    fn new() -> Result<Self> {
        unsafe {
            Ok(Self(CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?))
        }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

#[derive(Default)]
struct Retry {
    sequence: Option<u32>,
    failures: u8,
}

impl Retry {
    fn after_busy(&mut self, sequence: u32) -> Duration {
        if self.sequence != Some(sequence) {
            self.sequence = Some(sequence);
            self.failures = 0;
        }
        let delay = (50u64 << self.failures.min(5)).min(1000);
        self.failures = self.failures.saturating_add(1);
        Duration::from_millis(delay)
    }
}

pub fn spawn_clipboard_watcher(event_tx: crate::snapshots::Publisher) {
    std::thread::Builder::new()
        .name("pillfer-clipboard".into())
        .spawn(move || {
            let owner = Owner::new().ok();
            let listening = owner
                .as_ref()
                .is_some_and(|w| unsafe { AddClipboardFormatListener(w.0).is_ok() });
            let mut retry = Retry::default();
            let (mut history, mut next_id, mut last) = (Vec::new(), 1, None);
            loop {
                let seq = unsafe { GetClipboardSequenceNumber() };
                if last != Some(seq) {
                    if let Some(formats) = read_formats() {
                        last = Some(seq);
                        let changed = match formats {
                            Content::Image(data, v5) => {
                                push_image(&mut history, &mut next_id, data, v5)
                            }
                            Content::Text(text) => push_clip(&mut history, &mut next_id, text),
                            Content::Other => false,
                        };
                        if changed
                            && event_tx
                                .send(IslandEvent::ClipboardUpdated(history.clone()))
                                .is_err()
                        {
                            break;
                        }
                    } else {
                        // New clipboard notifications should wake us during backoff.
                        let wait = retry.after_busy(seq);
                        if listening {
                            unsafe {
                                let _ = MsgWaitForMultipleObjectsEx(
                                    None,
                                    wait.as_millis() as u32,
                                    QS_ALLINPUT,
                                    MWMO_INPUTAVAILABLE,
                                );
                                let mut msg = MSG::default();
                                for _ in 0..32 {
                                    if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                                        break;
                                    }
                                    if msg.message == WM_QUIT {
                                        return;
                                    }
                                    DispatchMessageW(&msg);
                                }
                            }
                        } else {
                            std::thread::sleep(wait);
                        }
                        continue;
                    }
                }
                if listening {
                    let mut msg = MSG::default();
                    unsafe {
                        if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                            break;
                        }
                        DispatchMessageW(&msg);
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(350));
                }
            }
        })
        .ok();
}

pub fn format_clip_preview(text: &str) -> String {
    let mut preview = String::with_capacity(50);
    let mut remaining = 46;
    for word in text.split_whitespace() {
        let separator = (!preview.is_empty()).then_some(' ');
        for ch in separator.into_iter().chain(word.chars()) {
            if remaining == 0 {
                preview.push('…');
                return preview;
            }
            preview.push(ch);
            remaining -= 1;
        }
    }
    preview
}

pub fn push_clip(history: &mut Vec<ClipEntry>, next_id: &mut u64, full_text: String) -> bool {
    let trimmed = full_text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let clipped: String = full_text.chars().take(16_384).collect();
    if history.first().is_some_and(|c| c.full_text == clipped) {
        return false;
    }
    history.retain(|c| c.full_text != clipped);
    let id = *next_id;
    *next_id += 1;
    history.insert(
        0,
        ClipEntry {
            id,
            preview: format_clip_preview(&clipped),
            full_text: clipped,
            image: None,
        },
    );
    history.truncate(MAX_CLIPS);
    true
}

enum Content {
    Image(Vec<u8>, bool),
    Text(String),
    Other,
}

// Only copy the raw bytes while holding the system clipboard.
fn read_formats() -> Option<Content> {
    let (image, text) = unsafe {
        OpenClipboard(None).ok()?;
        let image = read_block(CF_DIBV5, MAX_BYTES)
            .map(|bytes| (bytes, true))
            .or_else(|| read_block(CF_DIB, MAX_BYTES).map(|bytes| (bytes, false)));
        let text = if image.is_none() {
            read_block(CF_UNICODETEXT, 65536)
        } else {
            None
        };
        let _ = CloseClipboard();
        (image, text)
    };
    Some(match (image, text) {
        (Some((data, v5)), _) => Content::Image(data, v5),
        (_, Some(data)) => Content::Text(decode_text(&data)),
        _ => Content::Other,
    })
}

fn decode_text(bytes: &[u8]) -> String {
    let words = bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|w| *w != 0);
    char::decode_utf16(words)
        .map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

pub fn paste_text() -> Option<String> {
    let data = unsafe {
        OpenClipboard(None).ok()?;
        let data = read_block(CF_UNICODETEXT, 65536);
        let _ = CloseClipboard();
        data?
    };
    Some(decode_text(&data))
}

fn read_block(format: u32, limit: usize) -> Option<Vec<u8>> {
    unsafe {
        let h = HGLOBAL(GetClipboardData(format).ok()?.0);
        let size = GlobalSize(h);
        if size == 0 || (format != CF_UNICODETEXT && size > limit) {
            return None;
        }
        let ptr = GlobalLock(h).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size.min(limit)).to_vec();
        let _ = GlobalUnlock(h);
        Some(bytes)
    }
}

fn store_dib(dib: Vec<u8>) -> ClipPixels {
    // Small or poorly compressible images do not benefit from allocating a decoder.
    let maximum = (dib.len() * 7 / 8).min(8 * 1024 * 1024);
    if dib.len() >= 128 * 1024 {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        for chunk in dib.chunks(64 * 1024) {
            if encoder.write_all(chunk).is_err() || encoder.get_ref().len() > maximum {
                return ClipPixels::Raw(dib);
            }
        }
        if let Ok(mut bytes) = encoder.finish() && bytes.len() <= maximum {
            bytes.shrink_to_fit();
            return ClipPixels::Compressed { bytes, original_len: dib.len() };
        }
    }
    ClipPixels::Raw(dib)
}

#[cfg(test)]
fn read_dib(pixels: &ClipPixels) -> Result<Cow<'_, [u8]>> {
    match pixels {
        ClipPixels::Raw(bytes) => Ok(Cow::Borrowed(bytes)),
        ClipPixels::Compressed { bytes, original_len } => {
            ensure!(*original_len <= MAX_BYTES, "Clipboard DIB is too large");
            let mut dib = Vec::new();
            ZlibDecoder::new(bytes.as_slice()).take(*original_len as u64 + 1).read_to_end(&mut dib)?;
            ensure!(dib.len() == *original_len, "Clipboard DIB size mismatch");
            Ok(Cow::Owned(dib))
        }
    }
}

struct DibRgb<'a> {
    pixels: &'a [u8],
    width: u32,
    height: u32,
    stride: usize,
    bytes_per_pixel: usize,
    top_down: bool,
}

impl GenericImageView for DibRgb<'_> {
    type Pixel = Rgb<u8>;

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let row = if self.top_down { y } else { self.height - 1 - y };
        let offset = row as usize * self.stride + x as usize * self.bytes_per_pixel;
        Rgb([self.pixels[offset + 2], self.pixels[offset + 1], self.pixels[offset]])
    }
}

fn thumbnail_from_rgb_dib(dib: &[u8], width: u32, height: u32) -> Option<RgbaImage> {
    let field = |offset: usize| Some(u32::from_le_bytes(dib.get(offset..offset + 4)?.try_into().ok()?));
    let header = field(0)? as usize;
    let layout = field(12)?;
    let planes = layout as u16;
    let bits = layout >> 16;
    // The indexed, compressed, bitfield and color-profile formats stay on the
    // general decoder. In BI_RGB, the high byte of a 32-bit pixel is unused.
    if !matches!(header, 40 | 108 | 124) || planes != 1
        || !matches!(bits, 24 | 32) || field(16)? != 0 || field(32)? != 0
        || (header == 124 && (field(112)? != 0 || field(116)? != 0))
    {
        return None;
    }
    let bytes_per_pixel = (bits / 8) as usize;
    let stride = (width as usize).checked_mul(bytes_per_pixel)?.next_multiple_of(4);
    let end = header.checked_add(stride.checked_mul(height as usize)?)?;
    let rgb = DibRgb {
        pixels: dib.get(header..end)?,
        width,
        height,
        stride,
        bytes_per_pixel,
        top_down: (field(8)? as i32) < 0,
    };

    // Use the same filter and output dimensions as DynamicImage::thumbnail.
    let scale = 64.0 / f64::from(width.max(height));
    let scaled = |n| ((f64::from(n) * scale).round() as u32).max(1);
    let thumbnail = image::imageops::thumbnail(&rgb, scaled(width), scaled(height));
    Some(image::DynamicImage::ImageRgb8(thumbnail).into_rgba8())
}

fn decode_image(dib: Vec<u8>, v5: bool, digest: [u8; 32]) -> Option<(String, Arc<ClipImage>)> {
    if dib.len() > MAX_BYTES {
        return None;
    }
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(&dib)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w.max(h) > 16384 || w.checked_mul(h)? > 16_777_216 {
        return None;
    }
    let thumb = match thumbnail_from_rgb_dib(&dib, w, h) {
        Some(thumb) => thumb,
        None => image::DynamicImage::from_decoder(decoder).ok()?.thumbnail(64, 64).into_rgba8(),
    };
    Some((
        format!("{w} × {h}"),
        Arc::new(ClipImage {
            pixels: store_dib(dib),
            digest,
            v5,
            width: thumb.width(),
            height: thumb.height(),
            thumbnail: thumb.into_raw(),
        }),
    ))
}

fn push_image(history: &mut Vec<ClipEntry>, next_id: &mut u64, dib: Vec<u8>, v5: bool) -> bool {
    push_image_with_budget(history, next_id, dib, v5, MAX_BYTES)
}

fn push_image_with_budget(
    history: &mut Vec<ClipEntry>,
    next_id: &mut u64,
    dib: Vec<u8>,
    v5: bool,
    budget: usize,
) -> bool {
    let digest: [u8; 32] = Sha256::digest(&dib).into();
    if let Some(pos) = history
        .iter()
        .position(|c| c.image.as_ref().is_some_and(|i| i.digest == digest && i.v5 == v5))
    {
        if pos == 0 {
            return false;
        }
        history[..=pos].rotate_right(1);
        return true;
    }
    let Some((preview, image)) = decode_image(dib, v5, digest) else {
        return false;
    };
    // A DIB may fit on its own but exceed the history budget with its thumbnail.
    // Reject it before truncating the list or evicting any older images.
    let retained = |img: &ClipImage| img.pixels.retained_bytes() + img.thumbnail.capacity();
    if retained(&image) > budget {
        return false;
    }
    history.insert(
        0,
        ClipEntry {
            id: *next_id,
            preview,
            full_text: String::new(),
            image: Some(image),
        },
    );
    *next_id += 1;
    history.truncate(MAX_CLIPS);
    let (mut count, mut bytes) = (0, 0);
    history.retain(|item| {
        let Some(img) = &item.image else {
            return true;
        };
        count += 1;
        bytes += retained(img);
        count <= 6 && bytes <= budget
    });
    true
}

// CF_DIB uses bottom-up rows padded to DWORD boundaries. The preview is
// already mirrored and filtered, so retain its horizontal order and colors.
fn camera_size(frame: &island_core::booth::Frame) -> Result<usize> {
    let (width, height) = (frame.width, frame.height);
    ensure!(width > 0 && height > 0 && width.checked_mul(height).and_then(|n| n.checked_mul(4))
        .is_some_and(|n| n as usize == frame.rgba.len()), "Invalid photo dimensions");
    let stride = (width as usize * 3).next_multiple_of(4);
    let size = stride * height as usize;
    ensure!(size + 40 <= MAX_BYTES, "Photo exceeds clipboard limit");
    Ok(size + 40)
}

// Both Vec and GMEM_ZEROINIT provide zeroed header fields and row padding.
fn fill_camera(frame: &island_core::booth::Frame, dib: &mut [u8]) {
    let (width, height) = (frame.width, frame.height);
    let size = dib.len() - 40;
    let stride = size / height as usize;
    dib[0..4].copy_from_slice(&40u32.to_le_bytes());
    dib[4..8].copy_from_slice(&width.to_le_bytes());
    dib[8..12].copy_from_slice(&height.to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&24u16.to_le_bytes());
    dib[20..24].copy_from_slice(&(size as u32).to_le_bytes());
    let rows = frame.rgba.chunks_exact(width as usize * 4).rev();
    for (dst, src) in dib[40..].chunks_exact_mut(stride).zip(rows) {
        for (pixel, rgba) in dst.chunks_exact_mut(3).zip(src.chunks_exact(4)) {
            pixel.copy_from_slice(&[rgba[2], rgba[1], rgba[0]]);
        }
    }
}

#[cfg(test)]
fn camera_dib(frame: &island_core::booth::Frame) -> Result<Vec<u8>> {
    let mut dib = vec![0; camera_size(frame)?];
    fill_camera(frame, &mut dib);
    Ok(dib)
}

fn camera_block(frame: &island_core::booth::Frame) -> Result<GlobalBlock> {
    GlobalBlock::new(camera_size(frame)?, |dst| {
        fill_camera(frame, dst);
        Ok(())
    })
}

fn image_block(pixels: &ClipPixels) -> Result<GlobalBlock> {
    match pixels {
        ClipPixels::Raw(data) => GlobalBlock::copy(data),
        ClipPixels::Compressed { bytes, original_len } => {
            ensure!((1..=MAX_BYTES).contains(original_len), "Invalid clipboard DIB length");
            GlobalBlock::new(*original_len, |dst| {
                let mut decoder = ZlibDecoder::new(bytes.as_slice());
                decoder.read_exact(dst)?;
                ensure!(decoder.read(&mut [0])? == 0, "Clipboard DIB size mismatch");
                Ok(())
            })
        }
    }
}

pub(crate) fn write_camera_photo(frame: &island_core::booth::Frame) -> Result<()> {
    camera_block(frame)?.publish(CF_DIB)
}

pub fn write_clipboard_image(image: &ClipImage) -> Result<()> {
    image_block(&image.pixels)?.publish(if image.v5 { CF_DIBV5 } else { CF_DIB })
}

pub fn write_clipboard_text(text: &str) -> Result<()> {
    let bytes: Vec<_> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    write_bytes(CF_UNICODETEXT, &bytes)
}

pub fn write_clipboard_files(paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    write_bytes(CF_HDROP, &file_drop_bytes(paths)?)
}

fn file_drop_bytes(paths: &[String]) -> Result<Vec<u8>> {
    anyhow::ensure!(paths.iter().all(|p| std::path::Path::new(p).exists()), "Missing file");
    // DROPFILES header, offset 20, wide names.
    let mut bytes: Vec<_> = [20u32, 0, 0, 0, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    for p in paths {
        bytes.extend(p.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    Ok(bytes)
}

// Own the allocation until SetClipboardData succeeds. Prepare everything
// before opening the clipboard so decode failures leave its contents intact.
struct GlobalBlock(HGLOBAL);

impl Drop for GlobalBlock {
    fn drop(&mut self) {
        unsafe { let _ = GlobalFree(Some(self.0)); }
    }
}

impl GlobalBlock {
    fn new(size: usize, fill: impl FnOnce(&mut [u8]) -> Result<()>) -> Result<Self> {
        ensure!(size > 0, "Empty clipboard block");
        let mut block = Self(unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size)? });
        block.with_bytes(size, fill)?;
        Ok(block)
    }

    fn with_bytes<T>(&mut self, size: usize, visit: impl FnOnce(&mut [u8]) -> Result<T>) -> Result<T> {
        struct Lock(HGLOBAL);
        impl Drop for Lock {
            fn drop(&mut self) {
                unsafe { let _ = GlobalUnlock(self.0); }
            }
        }
        ensure!(size <= unsafe { GlobalSize(self.0) }, "Clipboard block too small");
        let ptr = unsafe { GlobalLock(self.0) }.cast::<u8>();
        ensure!(!ptr.is_null(), "GlobalLock failed");
        let _lock = Lock(self.0);
        visit(unsafe { std::slice::from_raw_parts_mut(ptr, size) })
    }

    fn copy(data: &[u8]) -> Result<Self> {
        Self::new(data.len(), |dst| {
            dst.copy_from_slice(data);
            Ok(())
        })
    }

    fn publish(self, format: u32) -> Result<()> {
        let owner = Owner::new()?;
        unsafe {
            OpenClipboard(Some(owner.0))?;
            let result = EmptyClipboard().and_then(|_| SetClipboardData(format, Some(HANDLE(self.0.0))));
            let _ = CloseClipboard();
            result?;
        }
        std::mem::forget(self);
        Ok(())
    }
}

fn write_bytes(format: u32, data: &[u8]) -> Result<()> {
    GlobalBlock::copy(data)?.publish(format)
}

#[cfg(test)]
#[path = "clipboard_isolated.rs"]
mod isolated;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_photo_matches_review_for_each_filter_and_row_padding() -> Result<()> {
        use island_core::booth::{Frame, Filter};
        for filter in Filter::ALL {
            for width in 1..=4 {
                let pixels = (0..width * 3 * 4).map(|n| (n * 5) as u8).collect();
                let frame = Frame::from_bgra(width, 3, pixels, filter).unwrap();
                let dib = camera_dib(&frame)?;
                camera_block(&frame)?.with_bytes(dib.len(), |bytes| {
                    ensure!(bytes == dib);
                    Ok(())
                })?;
                let decoded = BmpDecoder::new_without_file_header(Cursor::new(&dib))?;
                assert_eq!(image::DynamicImage::from_decoder(decoded)?.to_rgba8().as_raw(), &frame.rgba);
                let (_, clip) = decode_image(dib.clone(), false, [0; 32]).unwrap();
                assert_eq!(read_dib(&clip.pixels)?.as_ref(), &dib);
            }
        }
        Ok(())
    }

    #[test]
    fn busy_clipboard_backs_off_and_resets_for_new_copy() {
        let mut retry = Retry::default();
        assert_eq!(retry.after_busy(1), Duration::from_millis(50));
        assert_eq!(retry.after_busy(1), Duration::from_millis(100));
        for _ in 0..300 {
            retry.after_busy(1);
        }
        assert_eq!(retry.after_busy(1), Duration::from_secs(1));
        assert_eq!(retry.after_busy(2), Duration::from_millis(50));
    }

    #[test]
    fn unicode_preview_and_text_decode_match_clipboard_boundaries() {
        let data: Vec<u8> = "Gọi mẹ \u{1f4dd}\0unused"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_text(&data), "Gọi mẹ \u{1f4dd}");
        assert_eq!(decode_text(&[0x00, 0xd8, 0]), "�");
        let line = "ế".repeat(46);
        assert_eq!(format_clip_preview(&format!("  {line}   ")), line);
        assert_eq!(
            format_clip_preview(&format!("{line} x")),
            format!("{line}…")
        );
        assert_eq!(format_clip_preview("  Gọi   mẹ  "), "Gọi mẹ");
    }

    #[test]
    fn clip_history_dedups_and_truncates_preview() {
        let mut hist = Vec::new();
        let mut next_id = 1;
        assert!(push_clip(
            &mut hist,
            &mut next_id,
            "first line\nsecond line".into()
        ));
        assert!(!push_clip(
            &mut hist,
            &mut next_id,
            "first line\nsecond line".into()
        ));
        assert!(push_clip(&mut hist, &mut next_id, "x".repeat(70)));
        assert_eq!(hist.len(), 2);
        assert!(hist[0].preview.ends_with('…'));
        assert_eq!(hist[1].preview, "first line second line");
    }

    fn sample(n: u8, v5: bool) -> Vec<u8> {
        let size = if v5 { 124u32 } else { 40 };
        let mut bytes = vec![0; size as usize];
        bytes[..4].copy_from_slice(&size.to_le_bytes());
        bytes[4] = 1;
        bytes[8] = 1;
        bytes[12] = 1;
        bytes[14] = 24;
        bytes.extend([1, 2, n, 0]);
        bytes
    }
    #[test]
    fn dib_history_preserves_pixels_and_limits_images() {
        let (mut hist, mut id) = (vec![], 1);
        push_clip(&mut hist, &mut id, "text".into());
        for n in 1..=8 {
            let data = sample(n, n % 2 == 0);
            assert!(push_image(&mut hist, &mut id, data.clone(), n % 2 == 0));
            let img = hist[0].image.as_ref().unwrap();
            assert_eq!(read_dib(&img.pixels).unwrap().as_ref(), data);
            assert_eq!(&img.thumbnail[..4], &[n, 2, 1, 255]);
            assert!(!push_image(&mut hist, &mut id, data, n % 2 == 0));
        }
        assert_eq!(hist.len(), 7);
        assert_eq!(hist[6].full_text, "text");
        assert!(push_image(&mut hist, &mut id, sample(5, false), false));
        assert_eq!(hist[0].id, 6);
    }
    #[test]
    fn oversized_thumbnail_does_not_evict_any_history_entries() {
        let (mut history, mut id) = (vec![], 1);
        assert!(push_image(&mut history, &mut id, sample(1, false), false));
        for n in 1..MAX_CLIPS {
            assert!(push_clip(&mut history, &mut id, n.to_string()));
        }
        let ids = |items: &[ClipEntry]| items.iter().map(|item| item.id).collect::<Vec<_>>();
        let before = ids(&history);
        let next = id;
        let mut incoming = sample(2, true);
        incoming.resize(64 * 1024, 0);
        let budget = incoming.capacity();
        assert!(!push_image_with_budget(&mut history, &mut id, incoming, true, budget));
        assert_eq!(id, next);
        assert_eq!(ids(&history), before);
        assert!(history.last().unwrap().image.is_some());
    }

    #[test]
    fn large_screen_capture_is_compact_and_restores_original_dib() {
        let (w, h) = (1920u32, 1080u32);
        let mut original = sample(10, false);
        original[4..8].copy_from_slice(&w.to_le_bytes());
        original[8..12].copy_from_slice(&h.to_le_bytes());
        original.resize(40 + (w * h * 3) as usize, 0);
        let stride = (w * 3) as usize;
        for row in 0..h as usize {
            let shade = (row / 120) as u8;
            original[40 + row * stride..40 + (row + 1) * stride].fill(shade);
        }
        let mut history = Vec::new();
        let mut id = 1;
        assert!(push_image(&mut history, &mut id, original.clone(), false));
        let image = history[0].image.as_ref().unwrap();
        assert!(matches!(image.pixels, ClipPixels::Compressed { .. }));
        assert!(image.pixels.retained_bytes() < original.len() / 10);
        assert_eq!(read_dib(&image.pixels).unwrap().as_ref(), original);
        eprintln!("DIB {} bytes -> retained {} bytes", original.len(), image.pixels.retained_bytes());
        assert!(!push_image(&mut history, &mut id, original, false));
    }

    #[test]
    fn borrowed_dib_thumbnail_matches_the_full_decoder() {
        let (w, h) = (97u32, 79u32);
        for (bits, header_len) in [(24u16, 40usize), (24, 124), (32, 40), (32, 124)] {
            for top_down in [false, true] {
                let stride = (w as usize * usize::from(bits / 8)).next_multiple_of(4);
                let mut dib = vec![0u8; header_len + stride * h as usize];
                dib[..4].copy_from_slice(&(header_len as u32).to_le_bytes());
                dib[4..8].copy_from_slice(&w.to_le_bytes());
                let signed_height = if top_down { -(h as i32) } else { h as i32 };
                dib[8..12].copy_from_slice(&signed_height.to_le_bytes());
                dib[12..14].copy_from_slice(&1u16.to_le_bytes());
                dib[14..16].copy_from_slice(&bits.to_le_bytes());
                for (i, byte) in dib[header_len..].iter_mut().enumerate() {
                    *byte = (i % 251) as u8;
                }
                let decoder = BmpDecoder::new_without_file_header(Cursor::new(&dib)).unwrap();
                let full = image::DynamicImage::from_decoder(decoder)
                    .unwrap().thumbnail(64, 64).into_rgba8();
                assert_eq!(thumbnail_from_rgb_dib(&dib, w, h).unwrap(), full);
                assert!(thumbnail_from_rgb_dib(&dib[..dib.len() - 1], w, h).is_none());
            }
        }
    }

    #[test]
    fn incompressible_data_keeps_its_original_buffer() {
        let mut seed = 0x3715f32eu32;
        let original: Vec<u8> = (0..256 * 1024).map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        }).collect();
        let stored = store_dib(original.clone());
        assert!(matches!(stored, ClipPixels::Raw(_)));
        assert_eq!(read_dib(&stored).unwrap().as_ref(), original);
    }

    #[test]
    fn invalid_dib_is_skipped() {
        assert!(decode_image(vec![1; 12], false, [0; 32]).is_none());
        let mut big = sample(1, false);
        big[4..8].copy_from_slice(&20000u32.to_le_bytes());
        assert!(decode_image(big, false, [0; 32]).is_none());
    }
}
