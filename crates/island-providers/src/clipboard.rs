use anyhow::Result;
use crossbeam_channel::Sender;
use island_core::{ClipEntry, IslandEvent};
use std::ffi::c_void;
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

#[repr(C)]
struct DropFilesHeader {
    p_files: u32,
    pt_x: i32,
    pt_y: i32,
    f_nc: i32,
    f_wide: i32,
}

pub fn spawn_clipboard_watcher(event_tx: Sender<IslandEvent>) {
    std::thread::Builder::new()
        .name("pillfer-clipboard".into())
        .spawn(move || {
            let mut last_seq = unsafe { GetClipboardSequenceNumber() };
            let mut history: Vec<ClipEntry> = Vec::new();
            let mut next_id = 1u64;

            if let Some(txt) = read_clipboard_text() {
                if push_clip(&mut history, &mut next_id, txt) {
                    let _ = event_tx.send(IslandEvent::ClipboardUpdated(history.clone()));
                }
            }

            loop {
                std::thread::sleep(Duration::from_millis(350));
                let seq = unsafe { GetClipboardSequenceNumber() };
                if seq == last_seq {
                    continue;
                }
                last_seq = seq;
                if let Some(txt) = read_clipboard_text() {
                    if push_clip(&mut history, &mut next_id, txt) {
                        let _ = event_tx.send(IslandEvent::ClipboardUpdated(history.clone()));
                    }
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
            is_image: false,
        },
    );
    history.truncate(MAX_CLIPS);
    true
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let res = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hg = HGLOBAL(h.0);
            let ptr = GlobalLock(hg) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 32_768 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hg);
            Some(s)
        })();
        let _ = CloseClipboard();
        res
    }
}

pub fn write_clipboard_text(text: &str) -> Result<()> {
    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let byte_len = utf16.len() * std::mem::size_of::<u16>();

    unsafe {
        OpenClipboard(None)?;
        let res = (|| -> Result<()> {
            EmptyClipboard()?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, byte_len)?;
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                anyhow::bail!("GlobalLock failed");
            }
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0)))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}

pub fn write_clipboard_files(paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut wide_list: Vec<u16> = Vec::new();
    for p in paths {
        wide_list.extend(p.encode_utf16());
        wide_list.push(0);
    }
    wide_list.push(0); // double NUL terminator

    let hdr_size = std::mem::size_of::<DropFilesHeader>();
    let total_bytes = hdr_size + wide_list.len() * std::mem::size_of::<u16>();

    unsafe {
        OpenClipboard(None)?;
        let res = (|| -> Result<()> {
            EmptyClipboard()?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes)?;
            let ptr = GlobalLock(hmem) as *mut u8;
            if ptr.is_null() {
                anyhow::bail!("GlobalLock failed");
            }
            let hdr = DropFilesHeader {
                p_files: hdr_size as u32,
                pt_x: 0,
                pt_y: 0,
                f_nc: 0,
                f_wide: 1,
            };
            std::ptr::copy_nonoverlapping(&hdr as *const DropFilesHeader as *const u8, ptr, hdr_size);
            std::ptr::copy_nonoverlapping(
                wide_list.as_ptr() as *const u8,
                ptr.add(hdr_size),
                wide_list.len() * std::mem::size_of::<u16>(),
            );
            let _ = GlobalUnlock(hmem);
            let _: HANDLE = SetClipboardData(CF_HDROP, Some(HANDLE(hmem.0)))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        let _ = std::ptr::null::<c_void>();
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_history_dedups_and_truncates_preview() {
        let mut hist = Vec::new();
        let mut next_id = 1;
        assert!(push_clip(&mut hist, &mut next_id, "first line\nsecond line".into()));
        assert!(!push_clip(&mut hist, &mut next_id, "first line\nsecond line".into()));
        assert!(push_clip(&mut hist, &mut next_id, "x".repeat(70)));
        assert_eq!(hist.len(), 2);
        assert!(hist[0].preview.ends_with('…'));
        assert_eq!(hist[1].preview, "first line second line");
    }
}
