use crate::lyrics::fetch_synced_lyrics;
use crossbeam_channel::{Receiver, Sender};
use island_core::{IslandCommand, IslandEvent, MediaState};
use std::time::Instant;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{Buffer, InputStreamOptions};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

pub fn spawn_media_worker(
    event_tx: Sender<IslandEvent>,
    cmd_rx: Receiver<IslandCommand>,
    rt: tokio::runtime::Handle,
) {
    std::thread::Builder::new()
        .name("aether-smtc".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }

            let manager = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.join())
            {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!("SMTC manager unavailable: {e}");
                    return;
                }
            };

            // Coalesce WinRT callbacks; neither commands nor playback changes need polling.
            let (dirty, refresh) = crossbeam_channel::bounded(1);
            let _ = dirty.try_send(());
            let (lyrics_tx, lyrics_rx) = crossbeam_channel::unbounded::<(u64, Vec<island_core::LyricLine>)>();
            let dirty_cur = dirty.clone();
            let _cur_tok = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = dirty_cur.try_send(());
                Ok(())
            }));

            let mut hooked_session_id = String::new();
            let mut last_track_key = String::new();
            let mut cached_art: Option<(Vec<u8>, u32, u32, [f32; 3])> = None;
            let mut art_rev: u64 = 0;
            let mut current_state = MediaState::default();

            loop {
                crossbeam_channel::select! {
                    recv(lyrics_rx) -> result => {
                        if let Ok((rev, lyrics)) = result {
                            if rev == art_rev && current_state.active {
                                current_state.lyrics = lyrics;
                                let _ = event_tx.send(IslandEvent::MediaUpdated(current_state.clone()));
                            }
                        }
                        continue;
                    }
                    recv(refresh) -> _ => {}
                    recv(cmd_rx) -> result => {
                        let Ok(cmd) = result else { return };
                        if let Ok(sess) = manager.GetCurrentSession() {
                            match cmd {
                                IslandCommand::MediaToggle => {
                                    let _ = sess.TryTogglePlayPauseAsync();
                                }
                                IslandCommand::MediaNext => {
                                    let _ = sess.TrySkipNextAsync();
                                }
                                IslandCommand::MediaPrev => {
                                    let _ = sess.TrySkipPreviousAsync();
                                }
                                IslandCommand::MediaSeekMs(ms) => {
                                    let ticks = ms.max(0) * 10_000;
                                    let _ = sess.TryChangePlaybackPositionAsync(ticks);
                                }
                                _ => {}
                            }
                        }
                    }
                }

                if let Some((sess, id)) = pick_best_session(&manager) {
                    if id != hooked_session_id {
                        hooked_session_id = id.clone();
                        let d1 = dirty.clone();
                        let _ = sess.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                            let _ = d1.try_send(());
                            Ok(())
                        }));
                        let d2 = dirty.clone();
                        let _ = sess.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                            let _ = d2.try_send(());
                            Ok(())
                        }));
                        let d3 = dirty.clone();
                        let _ = sess.TimelinePropertiesChanged(&TypedEventHandler::new(
                            move |_, _| {
                                let _ = d3.try_send(());
                                Ok(())
                            },
                        ));
                    }

                    if let Some(mut next) = read_session_state(&sess, &id) {
                        let track_key = format!("{}|{}|{}", next.title, next.artist, next.album);
                        if track_key != last_track_key {
                            last_track_key = track_key.clone();
                            cached_art = read_thumbnail_rgba(&sess);
                            art_rev = art_rev.wrapping_add(1);

                            // Fetch synced lyrics asynchronously
                            let t = next.title.clone();
                            let a = next.artist.clone();
                            let d = next.duration_ms;
                            let tx = lyrics_tx.clone();
                            let rev = art_rev;
                            rt.spawn(async move {
                                let lrc = fetch_synced_lyrics(&t, &a, d).await;
                                if !lrc.is_empty() {
                                    let _ = tx.send((rev, lrc));
                                }
                            });
                        } else {
                            next.lyrics = current_state.lyrics.clone();
                        }

                        if let Some((rgba, w, h, acc)) = &cached_art {
                            next.artwork_rgba = Some(rgba.clone());
                            next.artwork_w = *w;
                            next.artwork_h = *h;
                            next.accent_rgb = *acc;
                            next.artwork_rev = art_rev;
                        } else {
                            next.accent_rgb = [0.38, 0.72, 1.0];
                        }
                        current_state = next.clone();
                        let _ = event_tx.send(IslandEvent::MediaUpdated(next));
                    }
                } else {
                    hooked_session_id.clear();
                    last_track_key.clear();
                    cached_art = None;
                    current_state = MediaState::default();
                    let _ = event_tx.send(IslandEvent::MediaUpdated(MediaState::default()));
                }

            }
        })
        .ok();
}

fn pick_best_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<(GlobalSystemMediaTransportControlsSession, String)> {
    if let Ok(cur) = manager.GetCurrentSession() {
        let id = cur
            .SourceAppUserModelId()
            .map(|s| s.to_string())
            .unwrap_or_default();
        return Some((cur, id));
    }
    let list = manager.GetSessions().ok()?;
    let count = list.Size().ok()?;
    for i in 0..count {
        if let Ok(s) = list.GetAt(i) {
            let id = s
                .SourceAppUserModelId()
                .map(|v| v.to_string())
                .unwrap_or_default();
            return Some((s, id));
        }
    }
    None
}

fn read_session_state(
    sess: &GlobalSystemMediaTransportControlsSession,
    aumid: &str,
) -> Option<MediaState> {
    let props = sess.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let info = sess.GetPlaybackInfo().ok()?;
    let status = info.PlaybackStatus().ok()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();

    let (pos_ms, dur_ms) = if let Ok(tl) = sess.GetTimelineProperties() {
        let pos = tl.Position().map(|d| d.Duration / 10_000).unwrap_or(0);
        let end = tl.EndTime().map(|d| d.Duration / 10_000).unwrap_or(0);
        (pos.max(0), end.max(0))
    } else {
        (0, 0)
    };

    Some(MediaState {
        active: !title.is_empty() || playing,
        playing,
        title,
        artist,
        album,
        source_app: format_source_app(aumid),
        position_ms: pos_ms,
        duration_ms: dur_ms,
        last_updated: Some(Instant::now()),
        artwork_rgba: None,
        artwork_w: 0,
        artwork_h: 0,
        artwork_rev: 0,
        accent_rgb: [0.38, 0.72, 1.0],
        lyrics: Vec::new(),
    })
}

fn read_thumbnail_rgba(
    sess: &GlobalSystemMediaTransportControlsSession,
) -> Option<(Vec<u8>, u32, u32, [f32; 3])> {
    let props = sess.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 12 * 1024 * 1024 {
        return None;
    }
    let buf = Buffer::Create(size).ok()?;
    let read_op = stream.ReadAsync(&buf, size, InputStreamOptions::None).ok()?;
    let filled = read_op.join().ok()?;
    let len = filled.Length().ok()? as usize;
    let data_reader = windows::Storage::Streams::DataReader::FromBuffer(&filled).ok()?;
    let mut bytes = vec![0u8; len];
    data_reader.ReadBytes(&mut bytes).ok()?;

    let img = image::load_from_memory(&bytes).ok()?;
    let trimmed = trim_letterbox(img);
    let square = trimmed.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3);
    let rgba = square.to_rgba8();
    let (w, h) = rgba.dimensions();
    let accent = extract_vibrant_accent(rgba.as_raw());
    Some((rgba.into_raw(), w, h, accent))
}

/// Auto-trims uniform dark letterbox bars on widescreen SMTC thumbnails (e.g. YouTube 16:9).
fn trim_letterbox(img: image::DynamicImage) -> image::DynamicImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 32 || h < 32 {
        return img;
    }
    let max_trim = (h as f32 * 0.18) as u32;
    let row_is_dark = |y: u32| -> bool {
        let mut sum = 0u64;
        let mut cnt = 0u64;
        for x in (0..w).step_by(4) {
            let p = rgba.get_pixel(x, y);
            sum += (p[0] as u64 + p[1] as u64 + p[2] as u64) / 3;
            cnt += 1;
        }
        cnt > 0 && (sum / cnt) < 12
    };
    let mut top = 0u32;
    while top < max_trim && row_is_dark(top) {
        top += 1;
    }
    let mut bot = 0u32;
    while bot < max_trim && row_is_dark(h - 1 - bot) {
        bot += 1;
    }
    let new_h = h.saturating_sub(top + bot);
    if (top > 2 || bot > 2) && new_h >= h / 2 {
        img.crop_imm(0, top, w, new_h)
    } else {
        img
    }
}

fn format_source_app(aumid: &str) -> String {
    let lower = aumid.to_lowercase();
    if lower.contains("spotify") {
        return "Spotify".into();
    }
    if lower.contains("chrome") {
        return "Chrome".into();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".into();
    }
    if lower.contains("applemusic") || lower.contains("apple.music") {
        return "Apple Music".into();
    }
    if lower.contains("firefox") {
        return "Firefox".into();
    }
    let base = aumid.split('!').next().unwrap_or(aumid);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.rsplit('.').next().unwrap_or(base);
    base.strip_suffix(".exe").unwrap_or(base).to_string()
}

fn extract_vibrant_accent(rgba: &[u8]) -> [f32; 3] {
    let (mut best_score, mut best_rgb) = (0.0f32, [0.38f32, 0.72, 1.0]);
    for px in rgba.chunks_exact(4).step_by(7) {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let sat = if max > 0.01 { (max - min) / max } else { 0.0 };
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        let score = sat * (1.0 - (lum - 0.55).abs());
        if score > best_score && lum > 0.18 && lum < 0.90 {
            best_score = score;
            best_rgb = [r, g, b];
        }
    }
    best_rgb
}
