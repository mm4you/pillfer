use crossbeam_channel::{Receiver, Sender};
use island_core::{AppAudioSession, AudioState, IslandCommand, IslandEvent};
use rustfft::{FftPlanner, num_complex::Complex};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, AudioSessionStateActive,
    IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_core::{GUID, Interface, PWSTR};

pub fn spawn_audio_workers(
    event_tx: Sender<IslandEvent>,
    cmd_rx: Receiver<IslandCommand>,
    is_playing_flag: Arc<AtomicBool>,
) {
    // 1) CoreAudio master + per-app session controller thread
    let tx_core = event_tx.clone();
    std::thread::Builder::new()
        .name("aether-coreaudio".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let Ok(enumerator) =
                (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
            else {
                tracing::warn!("IMMDeviceEnumerator unavailable");
                return;
            };

            let mut last_poll = Instant::now() - Duration::from_secs(5);
            let mut last_vol = -1.0f32;
            let mut last_muted = false;

            loop {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        IslandCommand::SetMasterVolume(v) => {
                            let clamped = v.clamp(0.0, 1.0);
                            if let Some(ep) = default_endpoint_volume(&enumerator) {
                                unsafe {
                                    let _ = ep.SetMasterVolumeLevelScalar(clamped, &GUID::zeroed());
                                }
                                let muted = unsafe { ep.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
                                last_vol = clamped;
                                last_muted = muted;
                                let _ = tx_core.send(IslandEvent::MasterAudioUpdated {
                                    volume: clamped,
                                    muted,
                                });
                            }
                        }
                        IslandCommand::ToggleMasterMute => {
                            if let Some(ep) = default_endpoint_volume(&enumerator) {
                                let cur = unsafe { ep.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
                                unsafe {
                                    let _ = ep.SetMute(!cur, &GUID::zeroed());
                                }
                                let vol = unsafe { ep.GetMasterVolumeLevelScalar().unwrap_or(0.5) };
                                last_vol = vol;
                                last_muted = !cur;
                                let _ = tx_core.send(IslandEvent::MasterAudioUpdated {
                                    volume: vol,
                                    muted: !cur,
                                });
                            }
                        }
                        IslandCommand::SetAppVolume { pid, volume } => {
                            set_app_session_volume(&enumerator, pid, volume.clamp(0.0, 1.0));
                            last_poll = Instant::now() - Duration::from_secs(5);
                        }
                        _ => {}
                    }
                }

                if last_poll.elapsed() >= Duration::from_millis(650) {
                    last_poll = Instant::now();
                    let (vol, muted) = default_endpoint_volume(&enumerator)
                        .map(|ep| unsafe {
                            (
                                ep.GetMasterVolumeLevelScalar().unwrap_or(0.5),
                                ep.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                            )
                        })
                        .unwrap_or((0.5, false));

                    if (vol - last_vol).abs() > 0.005 || muted != last_muted {
                        last_vol = vol;
                        last_muted = muted;
                        let _ = tx_core.send(IslandEvent::MasterAudioUpdated { volume: vol, muted });
                    }

                    let sessions = read_app_sessions(&enumerator);
                    let _ = tx_core.send(IslandEvent::AudioSessionsUpdated(AudioState {
                        master_volume: vol,
                        master_muted: muted,
                        spectrum: [0.0; 24],
                        sessions,
                    }));
                }

                std::thread::sleep(Duration::from_millis(35));
            }
        })
        .ok();

    // 2) WASAPI Loopback FFT Spectrum thread (sleeps when media isn't playing)
    std::thread::Builder::new()
        .name("aether-wasapi-fft".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            run_loopback_fft_loop(event_tx, is_playing_flag);
        })
        .ok();
}

fn default_endpoint_volume(enumerator: &IMMDeviceEnumerator) -> Option<IAudioEndpointVolume> {
    let dev = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    unsafe { dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok()
}

fn read_app_sessions(enumerator: &IMMDeviceEnumerator) -> Vec<AppAudioSession> {
    let mut map: HashMap<u32, AppAudioSession> = HashMap::new();
    let Ok(dev) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
        return Vec::new();
    };
    let Ok(mgr) = (unsafe { dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else {
        return Vec::new();
    };
    let Ok(list) = (unsafe { mgr.GetSessionEnumerator() }) else {
        return Vec::new();
    };
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    for i in 0..count {
        let Ok(ctrl) = (unsafe { list.GetSession(i) }) else {
            continue;
        };
        let state = unsafe { ctrl.GetState() };
        if state.ok() != Some(AudioSessionStateActive) {
            continue;
        }
        let Ok(ctrl2): windows_core::Result<IAudioSessionControl2> = ctrl.cast() else {
            continue;
        };
        let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
        if pid == 0 {
            continue;
        }
        let Ok(simple): windows_core::Result<ISimpleAudioVolume> = ctrl.cast() else {
            continue;
        };
        let volume = unsafe { simple.GetMasterVolume() }.unwrap_or(1.0);
        let muted = unsafe { simple.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
        let name = process_name(pid).unwrap_or_else(|| format!("PID {pid}"));
        map.entry(pid).or_insert(AppAudioSession {
            pid,
            name,
            volume,
            muted,
        });
    }
    let mut out: Vec<_> = map.into_values().collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn set_app_session_volume(enumerator: &IMMDeviceEnumerator, target_pid: u32, volume: f32) {
    let Ok(dev) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
        return;
    };
    let Ok(mgr) = (unsafe { dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else {
        return;
    };
    let Ok(list) = (unsafe { mgr.GetSessionEnumerator() }) else {
        return;
    };
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    for i in 0..count {
        let Ok(ctrl) = (unsafe { list.GetSession(i) }) else {
            continue;
        };
        let Ok(ctrl2): windows_core::Result<IAudioSessionControl2> = ctrl.cast() else {
            continue;
        };
        let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
        if pid == target_pid {
            if let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() {
                unsafe {
                    let _ = simple.SetMasterVolume(volume, &GUID::zeroed());
                }
            }
        }
    }
}

fn process_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    ok.ok()?;
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let file = full.rsplit('\\').next().unwrap_or(&full);
    Some(file.strip_suffix(".exe").unwrap_or(file).to_string())
}

fn run_loopback_fft_loop(event_tx: Sender<IslandEvent>, is_playing_flag: Arc<AtomicBool>) {
    let Ok(enumerator): windows_core::Result<IMMDeviceEnumerator> =
        (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return;
    };

    const FFT_N: usize = 1024;
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_N);
    let hann: Vec<f32> = (0..FFT_N)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_N - 1) as f32).cos()))
        .collect();
    let mut ring = vec![0.0f32; FFT_N];
    let mut ring_pos = 0usize;
    let mut smoothed = [0.0f32; 24];

    loop {
        if !is_playing_flag.load(Ordering::Relaxed) {
            if smoothed.iter().any(|&v| v > 0.01) {
                for v in &mut smoothed {
                    *v *= 0.7;
                    if *v < 0.01 {
                        *v = 0.0;
                    }
                }
                let _ = event_tx.send(IslandEvent::SpectrumUpdated(smoothed));
            }
            std::thread::sleep(Duration::from_millis(120));
            continue;
        }

        let Some((client, capture, sample_rate, channels, is_float)) = init_loopback(&enumerator)
        else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let _ = unsafe { client.Start() };

        while is_playing_flag.load(Ordering::Relaxed) {
            let mut got_audio = false;
            loop {
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                let hr = unsafe { capture.GetBuffer(&mut ptr, &mut frames, &mut flags, None, None) };
                if hr.is_err() || frames == 0 {
                    break;
                }
                got_audio = true;
                if (flags & 0x2) == 0 && !ptr.is_null() {
                    let ch = channels.max(1) as usize;
                    if is_float {
                        let samples = unsafe {
                            std::slice::from_raw_parts(ptr as *const f32, frames as usize * ch)
                        };
                        for frame in samples.chunks_exact(ch) {
                            let mono = frame.iter().sum::<f32>() / ch as f32;
                            ring[ring_pos] = mono;
                            ring_pos = (ring_pos + 1) % FFT_N;
                        }
                    } else {
                        let samples = unsafe {
                            std::slice::from_raw_parts(ptr as *const i16, frames as usize * ch)
                        };
                        for frame in samples.chunks_exact(ch) {
                            let mono = frame.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / ch as f32;
                            ring[ring_pos] = mono;
                            ring_pos = (ring_pos + 1) % FFT_N;
                        }
                    }
                }
                let _ = unsafe { capture.ReleaseBuffer(frames) };
            }

            if got_audio {
                let mut buf: Vec<Complex<f32>> = (0..FFT_N)
                    .map(|i| {
                        let s = ring[(ring_pos + i) % FFT_N];
                        Complex::new(s * hann[i], 0.0)
                    })
                    .collect();
                fft.process(&mut buf);

                let sr = sample_rate.max(8000) as f32;
                let min_f = 45.0f32;
                let max_f = (sr * 0.42).min(15000.0);
                for (b_idx, out_val) in smoothed.iter_mut().enumerate() {
                    let f0 = min_f * (max_f / min_f).powf(b_idx as f32 / 24.0);
                    let f1 = min_f * (max_f / min_f).powf((b_idx + 1) as f32 / 24.0);
                    let bin0 = ((f0 * FFT_N as f32 / sr).floor() as usize).clamp(1, FFT_N / 2 - 1);
                    let bin1 = ((f1 * FFT_N as f32 / sr).ceil() as usize).clamp(bin0 + 1, FFT_N / 2);
                    let mut peak = 0.0f32;
                    for bin in bin0..bin1 {
                        peak = peak.max(buf[bin].norm() / (FFT_N as f32 * 0.25));
                    }
                    let target = (peak.sqrt() * 1.45).clamp(0.0, 1.0);
                    if target > *out_val {
                        *out_val = *out_val * 0.35 + target * 0.65;
                    } else {
                        *out_val = *out_val * 0.78 + target * 0.22;
                    }
                }
                let _ = event_tx.send(IslandEvent::SpectrumUpdated(smoothed));
            }
            std::thread::sleep(Duration::from_millis(28));
        }

        let _ = unsafe { client.Stop() };
    }
}

fn init_loopback(
    enumerator: &IMMDeviceEnumerator,
) -> Option<(IAudioClient, IAudioCaptureClient, u32, u16, bool)> {
    let dev = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    let client: IAudioClient = unsafe { dev.Activate(CLSCTX_ALL, None) }.ok()?;
    let fmt_ptr: *mut WAVEFORMATEX = unsafe { client.GetMixFormat() }.ok()?;
    if fmt_ptr.is_null() {
        return None;
    }
    let fmt = unsafe { *fmt_ptr };
    let sample_rate = fmt.nSamplesPerSec;
    let channels = fmt.nChannels;
    let is_float = fmt.wFormatTag == 3 || (fmt.wFormatTag == 0xFFFE && fmt.wBitsPerSample == 32);
    let init_res = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            250_000,
            0,
            fmt_ptr,
            None,
        )
    };
    unsafe {
        CoTaskMemFree(Some(fmt_ptr as *const c_void));
    }
    init_res.ok()?;
    let capture: IAudioCaptureClient = unsafe { client.GetService() }.ok()?;
    Some((client, capture, sample_rate, channels, is_float))
}
