use anyhow::Result;
use crossbeam_channel::Sender;
use image::{ImageDecoder, codecs::bmp::BmpDecoder};
use island_core::ClipImage;
use island_core::{ClipEntry, IslandEvent};
use std::{io::Cursor, sync::Arc};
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

pub fn spawn_clipboard_watcher(event_tx: Sender<IslandEvent>) {
    std::thread::Builder::new()
        .name("pillfer-clipboard".into())
        .spawn(move || {
            let owner = Owner::new().ok();
            let listening = owner
                .as_ref()
                .is_some_and(|w| unsafe { AddClipboardFormatListener(w.0).is_ok() });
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
                        std::thread::sleep(Duration::from_millis(100));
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
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single.chars();
    let head: String = chars.by_ref().take(46).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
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
    unsafe {
        OpenClipboard(None).ok()?;
        let result = if let Some(data) = read_block(CF_DIBV5, MAX_BYTES) {
            Content::Image(data, true)
        } else if let Some(data) = read_block(CF_DIB, MAX_BYTES) {
            Content::Image(data, false)
        } else if let Some(data) = read_block(CF_UNICODETEXT, 65536) {
            let words: Vec<_> = data
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .take_while(|w| *w != 0)
                .collect();
            Content::Text(String::from_utf16_lossy(&words))
        } else {
            Content::Other
        };
        let _ = CloseClipboard();
        Some(result)
    }
}

pub fn paste_text() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let data = read_block(CF_UNICODETEXT, 65536);
        let _ = CloseClipboard();
        let data = data?;
        let words: Vec<_> = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
            .take_while(|w| *w != 0).collect();
        Some(String::from_utf16_lossy(&words))
    }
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

fn decode_image(dib: Vec<u8>, v5: bool) -> Option<(String, Arc<ClipImage>)> {
    if dib.len() > MAX_BYTES {
        return None;
    }
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(&dib)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w.max(h) > 16384 || w.checked_mul(h)? > 16_777_216 {
        return None;
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    let thumb = img.thumbnail(64, 64).to_rgba8();
    Some((
        format!("{w} × {h}"),
        Arc::new(ClipImage {
            dib,
            v5,
            width: thumb.width(),
            height: thumb.height(),
            thumbnail: thumb.into_raw(),
        }),
    ))
}

fn push_image(history: &mut Vec<ClipEntry>, next_id: &mut u64, dib: Vec<u8>, v5: bool) -> bool {
    if let Some(pos) = history
        .iter()
        .position(|c| c.image.as_ref().is_some_and(|i| i.dib == dib && i.v5 == v5))
    {
        if pos == 0 {
            return false;
        }
        history[..=pos].rotate_right(1);
        return true;
    }
    let Some((preview, image)) = decode_image(dib, v5) else {
        return false;
    };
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
        bytes += img.dib.len();
        count <= 6 && bytes <= MAX_BYTES
    });
    true
}

pub fn write_clipboard_image(image: &ClipImage) -> Result<()> {
    write_bytes(if image.v5 { CF_DIBV5 } else { CF_DIB }, &image.dib)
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
    // DROPFILES header, offset 20, wide names.
    let mut bytes: Vec<_> = [20u32, 0, 0, 0, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    for p in paths {
        bytes.extend(p.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    write_bytes(CF_HDROP, &bytes)
}

fn write_bytes(format: u32, data: &[u8]) -> Result<()> {
    let owner = Owner::new()?;
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, data.len())?;
        let result = (|| -> Result<()> {
            let dst = GlobalLock(mem).cast::<u8>();
            anyhow::ensure!(!dst.is_null(), "GlobalLock failed");
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            let _ = GlobalUnlock(mem);
            OpenClipboard(Some(owner.0))?;
            let write =
                EmptyClipboard().and_then(|_| SetClipboardData(format, Some(HANDLE(mem.0))));
            let _ = CloseClipboard();
            write?;
            Ok(())
        })();
        if result.is_err() {
            let _ = GlobalFree(Some(mem));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(img.dib, data);
            assert_eq!(&img.thumbnail[..4], &[n, 2, 1, 255]);
            assert!(!push_image(&mut hist, &mut id, data, n % 2 == 0));
        }
        assert_eq!(hist.len(), 7);
        assert_eq!(hist[6].full_text, "text");
        assert!(push_image(&mut hist, &mut id, sample(5, false), false));
        assert_eq!(hist[0].id, 6);
    }
    #[test]
    fn invalid_dib_is_skipped() {
        assert!(decode_image(vec![1; 12], false).is_none());
        let mut big = sample(1, false);
        big[4..8].copy_from_slice(&20000u32.to_le_bytes());
        assert!(decode_image(big, false).is_none());
    }
}
