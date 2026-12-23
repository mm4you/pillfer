// Run in child processes without touching the user's interactive clipboard.
use super::*;
use windows_sys::Win32::System::{
    ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
    Threading::GetCurrentProcess,
};

#[test]
fn shell_reads_saved_photo_files_without_touching_the_clipboard() -> Result<()> {
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    let temp = tempfile::tempdir()?;
    let mut files = Vec::new();
    let mut expected = Vec::new();
    for filter in island_core::booth::Filter::ALL {
        let frame = island_core::booth::Frame::from_bgra(5, 3, (0..60).collect(), filter).unwrap();
        let dib = camera_dib(&frame)?;
        let decoded = BmpDecoder::new_without_file_header(Cursor::new(&dib))?;
        let image = image::DynamicImage::from_decoder(decoded)?.to_rgba8();
        assert_eq!(image.as_raw(), &frame.rgba);
        let path = temp.path().join(format!("Ảnh chụp {filter:?} 📷.png"));
        image.save(&path)?;
        files.push(path.to_string_lossy().into_owned());
        expected.push(image);
    }
    for paths in [&files[..1], &files[..]] {
        let bytes = file_drop_bytes(paths)?;
        let mem = GlobalBlock::copy(&bytes)?;
        let drop = HDROP(mem.0.0);
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        let mut read = Vec::new();
        for i in 0..count {
            let n = unsafe { DragQueryFileW(drop, i, None) };
            let mut buf = vec![0u16; n as usize + 1];
            let len = unsafe { DragQueryFileW(drop, i, Some(&mut buf)) };
            buf.truncate(len as usize);
            read.push(buf);
        }

        assert_eq!(read.len(), paths.len());
        for (i, units) in read.iter().enumerate() {
            let path = String::from_utf16(units)?;
            assert_eq!(path, paths[i]);
            assert_eq!(image::open(path)?.to_rgba8(), expected[i]);
        }
    }
    std::fs::remove_file(&files[0])?;
    assert!(file_drop_bytes(&files).is_err());
    Ok(())
}

fn memory() -> Result<PROCESS_MEMORY_COUNTERS_EX> {
    let mut info = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    ensure!(
        unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut info as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size,
            )
        } != 0
    );
    Ok(info)
}

#[test]
#[ignore = "measures twelve synthetic 1080p images in a child process"]
fn camera_clipboard_roundtrip() -> Result<()> {
    const CHILD: &str = "PILLFER_CLIP_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe()?)
            .env(CHILD, "1")
            .args([
                "--exact",
                "clipboard::isolated::camera_clipboard_roundtrip",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .output()?;
        let log = String::from_utf8_lossy(&output.stderr);
        eprint!("{log}");
        ensure!(
            output.status.success() && log.contains("isolated roundtrip complete"),
            "child failed"
        );
        return Ok(());
    }

    let baseline = memory()?.PrivateUsage;
    let mut history = Vec::new();
    let mut next = 0;
    let mut originals = Vec::new();
    let mut seed = 987654321u32;
    for i in 1..=12u8 {
        let mut frame = island_core::booth::Frame {
            width: 1920,
            height: 1080,
            rgba: vec![i; 1920 * 1080 * 4],
            swatches: vec![],
            filter: Default::default(),
        };
        // Alternate flat colour and incompressible pixels to exercise both storage modes.
        if i % 2 == 0 {
            for px in frame.rgba.chunks_exact_mut(4) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                px.copy_from_slice(&seed.to_le_bytes());
            }
        }
        let data = camera_dib(&frame)?;
        drop(frame);
        originals.push(<[u8; 32]>::from(Sha256::digest(&data)));
        ensure!(push_image(&mut history, &mut next, data, false));
        ensure!(
            matches!(
                history[0].image.as_ref().unwrap().pixels,
                ClipPixels::Raw(_)
            ) == (i % 2 == 0)
        );
        ensure!(history.len() == usize::from(i.min(6)));
        let retained: usize = history
            .iter()
            .filter_map(|e| e.image.as_ref())
            .map(|img| img.pixels.retained_bytes() + img.thumbnail.capacity())
            .sum();
        ensure!(retained <= MAX_BYTES);
        eprintln!(
            "frame {i}: private={} retained={retained}",
            memory()?.PrivateUsage
        );
    }
    for (i, entry) in history.iter().enumerate() {
        let img = entry.image.as_ref().unwrap();
        image_block(&img.pixels)?.with_bytes(40 + 1920 * 1080 * 3, |data| {
            ensure!(<[u8; 32]>::from(Sha256::digest(&*data)) == originals[11 - i]);
            let rgb = thumbnail_from_rgb_dib(data, 1920, 1080).unwrap();
            ensure!(rgb.as_raw() == &img.thumbnail);
            Ok(())
        })?;
    }
    drop(history);
    let info = memory()?;
    eprintln!(
        "isolated roundtrip complete baseline={baseline} private={} peak_ws={}",
        info.PrivateUsage, info.PeakWorkingSetSize
    );
    Ok(())
}

#[test]
fn direct_clipboard_block_rejects_incorrect_decoded_size() -> Result<()> {
    let data = vec![59; 256 * 1024];
    let ClipPixels::Compressed { bytes, original_len } = store_dib(data.clone()) else {
        anyhow::bail!("expected compressed test image")
    };
    let mut damaged = bytes.clone();
    damaged[0] ^= 0xff;
    ensure!(image_block(&ClipPixels::Compressed { bytes: damaged, original_len }).is_err());
    for len in [0, original_len - 1, original_len + 1, MAX_BYTES + 1] {
        ensure!(image_block(&ClipPixels::Compressed { bytes: bytes.clone(), original_len: len }).is_err());
    }
    for pixels in [ClipPixels::Raw(data.clone()), ClipPixels::Compressed { bytes, original_len }] {
        image_block(&pixels)?.with_bytes(original_len, |dst| {
            ensure!(dst == data);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "compares 1080p HGLOBAL preparation in separate processes, never publishes"]
fn compare_clipboard_blocks() -> Result<()> {
    const MODE: &str = "PILLFER_BLOCK_BENCH";
    let Ok(mode) = std::env::var(MODE) else {
        let mut reference = String::new();
        for variant in ["camera-copy", "camera-direct", "history-copy", "history-direct"] {
            let out = std::process::Command::new(std::env::current_exe()?)
                .env(MODE, variant)
                .args(["--exact", "clipboard::isolated::compare_clipboard_blocks", "--ignored",
                    "--nocapture", "--test-threads=1"])
                .output()?;
            let log = String::from_utf8(out.stderr)?;
            eprint!("{log}");
            ensure!(out.status.success(), "child failed");
            let digest = log.lines().find(|s| s.starts_with("digest=")).unwrap();
            if reference.is_empty() { reference = digest.to_owned(); }
            ensure!(reference == digest);
        }
        return Ok(());
    };
    let camera = mode.starts_with("camera");
    let mut frame = island_core::booth::Frame {
        width: 1920, height: 1080, rgba: vec![0x55; 1920 * 1080 * 4],
        swatches: vec![], filter: Default::default(),
    };
    let len = camera_size(&frame)?;
    let history = if camera {
        None
    } else {
        let pixels = store_dib(camera_dib(&frame)?);
        ensure!(matches!(pixels, ClipPixels::Compressed { .. }));
        frame.rgba = Vec::new();
        Some(pixels)
    };
    let before = memory()?;
    let mut peak = 0;
    let mut working = 0;
    let mut digest = [0;32];
    for i in 0..6 {
        let staged = if mode.ends_with("-copy") {
            Some(match &history {
                Some(pixels) => read_dib(pixels)?.into_owned(),
                None => camera_dib(&frame)?,
            })
        } else { None };
        let mut block = match (&staged, &history) {
            (Some(data), _) => GlobalBlock::copy(data)?,
            (_, Some(pixels)) => image_block(pixels)?,
            _ => camera_block(&frame)?,
        };
        let counters = memory()?;
        peak = peak.max(counters.PrivateUsage);
        working = working.max(counters.WorkingSetSize);
        drop(staged);
        if i == 0 {
            digest = block.with_bytes(len, |dst| Ok(Sha256::digest(dst).into()))?;
        }
    }
    let after = memory()?;
    eprintln!("{mode} bytes={len} private_delta={} ws_delta={} after_delta={}",
        peak as i64 - before.PrivateUsage as i64, working as i64 - before.WorkingSetSize as i64,
        after.PrivateUsage as i64 - before.PrivateUsage as i64);
    eprintln!("digest={digest:?}");
    Ok(())
}
