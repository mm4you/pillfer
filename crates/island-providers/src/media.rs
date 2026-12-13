use crate::lyrics::fetch_synced_lyrics;
use crossbeam_channel::Receiver;
use island_core::{IslandCommand, IslandEvent, MediaState};
use std::time::{Duration, Instant};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties as Properties;

type Cover = (std::sync::Arc<[u8]>, u32, u32, [f32; 3]);

#[derive(Default)]
struct Artwork {
    image: Option<Cover>,
    rev: u64,
    failures: usize,
    due: Option<Instant>,
}

impl Artwork {
    fn refresh(
        &mut self,
        changed: bool,
        properties_event: bool,
        now: Instant,
        load: impl FnOnce() -> Option<Cover>,
    ) {
        if changed {
            self.image = None;
            self.failures = 0;
            self.due = None;
        }
        if !changed && !properties_event && !self.due.is_some_and(|deadline| now >= deadline) {
            return;
        }
        // Browser metadata may arrive before the thumbnail. An event for the same
        // song can also replace a placeholder without changing the lyric request.
        if let Some(image) = load() {
            if self.image.as_ref() != Some(&image) {
                self.rev = self.rev.wrapping_add(1).max(1);
                self.image = Some(image);
            }
            self.failures = 0;
            self.due = None;
        } else {
            let backoff = [250, 750, 1500, 3000, 6000, 12000];
            self.due = backoff
                .get(self.failures)
                .map(|ms| now + Duration::from_millis(*ms));
            self.failures = self.failures.saturating_add(1);
        }
    }
}

struct SessionHooks {
    session: GlobalSystemMediaTransportControlsSession,
    media: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

impl Drop for SessionHooks {
    fn drop(&mut self) {
        if let Some(token) = self.media {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{Buffer, InputStreamOptions};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

pub fn spawn_media_worker(
    event_tx: crate::snapshots::Publisher,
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
            let (session_tx, session_rx) = crossbeam_channel::bounded(1);
            let (props_tx, props_rx) = crossbeam_channel::bounded(1);
            let _keep_session_channel_open = session_tx.clone();
            let _cur_tok = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = session_tx.try_send(());
                Ok(())
            }));

            let mut hooked_session_id = String::new();
            let mut hooks = None;
            let mut art = Artwork::default();
            let mut track_rev: u64 = 0;
            let mut current_state = MediaState::default();

            loop {
                let mut properties_event = false;
                let mut session_event = false;
                let retry = art.due.map(crossbeam_channel::at).unwrap_or_else(crossbeam_channel::never);
                crossbeam_channel::select! {
                    recv(session_rx) -> _ => session_event = true,
                    recv(props_rx) -> _ => properties_event = true,
                    recv(retry) -> _ => {
                        // Avoid a busy loop if the session disappears or its metadata fails.
                        properties_event = true;
                        art.due = None;
                    }
                    recv(lyrics_rx) -> result => {
                        if let Ok((rev, lyrics)) = result {
                            if rev == track_rev && current_state.active {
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
                    let new_session = hooks.is_none() || session_event || id != hooked_session_id;
                    if new_session {
                        hooked_session_id = id.clone();
                        let d1 = props_tx.clone();
                        let d2 = dirty.clone();
                        let d3 = dirty.clone();
                        hooks = Some(SessionHooks {
                            session:sess.clone(),
                            media:sess.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                                let _ = d1.try_send(());
                                Ok(())
                            })).ok(),
                            playback:sess.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                                let _ = d2.try_send(());
                                Ok(())
                            })).ok(),
                            timeline:sess.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                                let _ = d3.try_send(());
                                Ok(())
                            })).ok(),
                        });
                    }

                    if let Some((mut next, props)) = read_session_state(&sess, &id) {
                        let changed = new_session || next.title != current_state.title
                            || next.artist != current_state.artist || next.album != current_state.album;
                        let previous = art.rev;
                        art.refresh(changed, properties_event, Instant::now(), || read_thumbnail_rgba(&props));
                        if art.rev != previous {
                            tracing::info!("SMTC artwork ready (revision {})", art.rev);
                        }
                        if changed {
                            track_rev = track_rev.wrapping_add(1);

                            // Fetch synced lyrics asynchronously
                            let t = next.title.clone();
                            let a = next.artist.clone();
                            let d = next.duration_ms;
                            let tx = lyrics_tx.clone();
                            let rev = track_rev;
                            rt.spawn(async move {
                                let lrc = fetch_synced_lyrics(&t, &a, d).await;
                                if !lrc.is_empty() {
                                    let _ = tx.send((rev, lrc));
                                }
                            });
                        } else {
                            next.lyrics = current_state.lyrics.clone();
                        }

                        if let Some((rgba, w, h, acc)) = &art.image {
                            next.artwork_rgba = Some(rgba.clone());
                            next.artwork_w = *w;
                            next.artwork_h = *h;
                            next.accent_rgb = *acc;
                            next.artwork_rev = art.rev;
                        } else {
                            next.accent_rgb = [0.38, 0.72, 1.0];
                        }
                        current_state = next.clone();
                        let _ = event_tx.send(IslandEvent::MediaUpdated(next));
                    }
                } else {
                    hooked_session_id.clear();
                    hooks = None;
                    art.image = None;
                    art.due = None;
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
) -> Option<(MediaState, Properties)> {
    let props = sess.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let info = sess.GetPlaybackInfo().ok()?;
    let status = info.PlaybackStatus().ok()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let album = props
        .AlbumTitle()
        .map(|s| s.to_string())
        .unwrap_or_default();

    let (pos_ms, dur_ms) = if let Ok(tl) = sess.GetTimelineProperties() {
        let pos = tl.Position().map(|d| d.Duration / 10_000).unwrap_or(0);
        let end = tl.EndTime().map(|d| d.Duration / 10_000).unwrap_or(0);
        (pos.max(0), end.max(0))
    } else {
        (0, 0)
    };

    Some((
        MediaState {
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
        },
        props,
    ))
}

fn read_thumbnail_rgba(props: &Properties) -> Option<Cover> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok()?;
    if size == 0 || size > 12 * 1024 * 1024 {
        return None;
    }
    let buf = Buffer::Create(size).ok()?;
    let read_op = stream
        .ReadAsync(&buf, size, InputStreamOptions::None)
        .ok()?;
    let filled = read_op.join().ok()?;
    let len = filled.Length().ok()? as usize;
    let data_reader = windows::Storage::Streams::DataReader::FromBuffer(&filled).ok()?;
    let mut bytes = vec![0u8; len];
    data_reader.ReadBytes(&mut bytes).ok()?;
    // Release the WinRT copy before allocating decoded pixels.
    drop((data_reader, filled, buf, stream, thumb_ref));

    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let rgba = prepare_cover(&img);
    drop(img);
    let (w, h) = rgba.dimensions();
    let accent = extract_vibrant_accent(rgba.as_raw());
    Some((rgba.into_raw().into(), w, h, accent))
}

/// Auto-trims uniform dark letterbox bars on widescreen SMTC thumbnails (e.g. YouTube 16:9).
fn letterbox_rows(img: &image::DynamicImage) -> (u32, u32) {
    use image::GenericImageView;
    let (w, h) = img.dimensions();
    if w < 32 || h < 32 {
        return (0, h);
    }
    let max_trim = (h as f32 * 0.18) as u32;
    let row_is_dark = |y: u32| -> bool {
        let mut sum = 0u64;
        let mut cnt = 0u64;
        for x in (0..w).step_by(4) {
            let p = img.get_pixel(x, y);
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
        (top, new_h)
    } else {
        (0, h)
    }
}

fn prepare_cover(img: &image::DynamicImage) -> image::RgbaImage {
    use image::DynamicImage::{ImageRgb8, ImageRgba8};
    let (top, height) = letterbox_rows(img);
    match img {
        ImageRgb8(rgb) => ImageRgb8(resize_cover_view(rgb, top, height)).into_rgba8(),
        ImageRgba8(rgba) => resize_cover_view(rgba, top, height),
        _ => img.crop_imm(0, top, img.width(), height)
            .resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3)
            .into_rgba8(),
    }
}

fn resize_cover_view<I: image::GenericImageView>(
    img: &I,
    top: u32,
    height: u32,
) -> image::ImageBuffer<I::Pixel, Vec<<I::Pixel as image::Pixel>::Subpixel>>
where
    I::Pixel: 'static,
    <I::Pixel as image::Pixel>::Subpixel: 'static,
{
    use image::imageops::{FilterType, crop_imm, resize};
    let width = img.width();
    // Borrow the trimmed rectangle. This avoids copying every decoded pixel
    // before downsampling, while retaining the same framing and resize filter.
    let view = crop_imm(img, 0, top, width, height);
    let scale = 256.0 / f64::from(width.min(height));
    let scaled = |n| (f64::from(n) * scale).round() as u32;
    let scaled_w = scaled(width);
    let scaled_h = scaled(height);
    let resized = resize(&*view, scaled_w, scaled_h, FilterType::Lanczos3);
    if scaled_w == 256 && scaled_h == 256 {
        resized
    } else {
        crop_imm(&resized, (scaled_w - 256) / 2, (scaled_h - 256) / 2, 256, 256).to_image()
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

#[cfg(test)]
#[test]
#[ignore = "requires an active Windows media session with artwork"]
fn live_thumbnail() -> anyhow::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
    let (session, id) = pick_best_session(&manager).ok_or_else(|| anyhow::anyhow!("No session"))?;
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    println!("Source {}", format_source_app(&id));
    let thumb = props.Thumbnail()?;
    let stream = thumb.OpenReadAsync()?.join()?;
    println!(
        "Thumbnail: {} bytes, {}",
        stream.Size()?,
        stream.ContentType()?
    );
    let (data, w, h, _) =
        read_thumbnail_rgba(&props).ok_or_else(|| anyhow::anyhow!("Cannot decode thumbnail"))?;
    assert_eq!((w, h, data.len()), (256, 256, 256 * 256 * 4));
    assert!(data.chunks_exact(4).any(|p| p[3] > 0));
    Ok(())
}

#[test]
fn late_cover_retries_and_refreshes_without_track_change() {
    let mut art = Artwork::default();
    let t = Instant::now();
    let cover = |n| Some((vec![n; 4].into(), 1, 1, [0.; 3]));
    art.refresh(true, false, t, || None);
    art.refresh(false, false, t, || {
        panic!("timeline must not load the image")
    });
    art.refresh(false, false, t + Duration::from_millis(251), || cover(1));
    assert_eq!(art.rev, 1);
    assert!(art.due.is_none());
    art.refresh(false, true, t, || cover(2));
    assert_eq!(art.rev, 2);
    art.refresh(false, true, t, || None);
    assert_eq!(art.image, cover(2));
    art.refresh(true, false, t, || None);
    assert!(art.image.is_none());
    for _ in 0..6 {
        art.refresh(false, false, art.due.unwrap(), || None);
    }
    assert!(art.due.is_none());
    art.refresh(false, true, t, || cover(3));
    assert_eq!(art.rev, 3);
}

#[test]
fn borrowed_cover_crop_matches_previous_pixels() {
    use image::{DynamicImage, GrayImage, Luma, Rgb, RgbImage, Rgba, RgbaImage, imageops::FilterType};
    for (width, height) in [(371, 211), (185, 279), (257, 257)] {
        let content = |x: u32, y: u32| -> [u8; 3] {
            if y < 9 || y >= height - 13 {
                [0, 0, 0]
            } else {
                [100 + (x % 137) as u8, 70 + (y % 119) as u8, 77]
            }
        };
        let rgb = RgbImage::from_fn(width, height, |x, y| Rgb(content(x, y)));
        let rgba = RgbaImage::from_fn(width, height, |x, y| {
            let [r, g, b] = content(x, y);
            Rgba([r, g, b, 80 + (x % 176) as u8])
        });
        let gray = GrayImage::from_fn(width, height, |x, y| Luma([content(x, y)[0]]));
        for src in [DynamicImage::ImageRgb8(rgb), DynamicImage::ImageRgba8(rgba), DynamicImage::ImageLuma8(gray)] {
            assert_eq!(letterbox_rows(&src), (9, height - 22));
            let expected = src.crop_imm(0, 9, width, height - 22)
                .resize_to_fill(256, 256, FilterType::Lanczos3).into_rgba8();
            assert_eq!(prepare_cover(&src), expected);
        }
    }
}
