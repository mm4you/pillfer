use crate::clipboard::write_clipboard_text;
use anyhow::Result;
use crossbeam_channel::Sender;
use island_core::IslandEvent;
use std::ffi::c_void;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

pub fn spawn_region_ocr(x: i32, y: i32, w: i32, h: i32, event_tx: Sender<IslandEvent>) {
    std::thread::Builder::new()
        .name("pillfer-ocr".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            match run_region_ocr(x, y, w, h) {
                Ok(text) => {
                    let trimmed = text.trim().to_string();
                    if trimmed.is_empty() {
                        let _ = event_tx.send(IslandEvent::Toast {
                            title: "OCR".into(),
                            body: "No text detected".into(),
                        });
                    } else {
                        let _ = write_clipboard_text(&trimmed);
                        let lines = trimmed.lines().count();
                        let _ = event_tx.send(IslandEvent::OcrCompleted(trimmed));
                        let _ = event_tx.send(IslandEvent::Toast {
                            title: "OCR Copied".into(),
                            body: format!("{lines} line(s) copied"),
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!("OCR failed: {e}");
                    let _ = event_tx.send(IslandEvent::Toast {
                        title: "OCR Failed".into(),
                        body: "See log".into(),
                    });
                }
            }
        })
        .ok();
}

pub fn run_region_ocr(x: i32, y: i32, w: i32, h: i32) -> Result<String> {
    if w < 4 || h < 4 {
        anyhow::bail!("Region too small");
    }
    let bgra = capture_bgra_region(x, y, w, h)?;

    let dw = DataWriter::new()?;
    dw.WriteBytes(&bgra)?;
    let ibuf = dw.DetachBuffer()?;
    let sb = SoftwareBitmap::CreateCopyFromBuffer(&ibuf, BitmapPixelFormat::Bgra8, w, h)?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let result = engine.RecognizeAsync(&sb)?.join()?;

    let lines = result.Lines()?;
    let mut collected = Vec::new();
    for line in lines {
        if let Ok(t) = line.Text() {
            let s = t.to_string_lossy();
            if !s.is_empty() {
                collected.push(s);
            }
        }
    }
    Ok(collected.join("\n"))
}

fn capture_bgra_region(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>> {
    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            anyhow::bail!("GetDC failed");
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        let hbmp = CreateCompatibleBitmap(hdc_screen, w, h);
        let old = SelectObject(hdc_mem, hbmp.into());

        let blit_ok = BitBlt(
            hdc_mem,
            0,
            0,
            w,
            h,
            Some(hdc_screen),
            x,
            y,
            SRCCOPY | CAPTUREBLT,
        )
        .is_ok();

        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        if blit_ok {
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down BGRA
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let _ = GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut bi,
                DIB_RGB_COLORS,
            );
        }

        let _ = SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);

        if !blit_ok {
            anyhow::bail!("BitBlt failed");
        }
        Ok(buf)
    }
}
