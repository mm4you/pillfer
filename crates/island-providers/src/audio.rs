use crossbeam_channel::Receiver;
use island_core::{AppAudioSession, AudioState, IslandCommand, IslandEvent};
use rustfft::{FftPlanner, num_complex::Complex};
use std::collections::HashMap;
use std::ffi::c_void;
use island_core::ProviderActivity;
use crossbeam_channel::RecvTimeoutError;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, AudioSessionStateActive,
    IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_core::{GUID, Interface, PCWSTR, PWSTR};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, EDataFlow, ERole, IMMNotificationClient, IMMNotificationClient_Impl,
};

// In particular, the previous output can stay connected and keep yielding
// silent loopback packets after an application changes the default device.
#[windows_core::implement(IMMNotificationClient)]
struct OutputWake(crossbeam_channel::Sender<()>);

impl IMMNotificationClient_Impl for OutputWake_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows_core::Result<()> {
        if flow == eRender && role == eConsole {
            let _ = self.0.try_send(());
        }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows_core::Result<()> { Ok(()) }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows_core::Result<()> { Ok(()) }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows_core::Result<()> { Ok(()) }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &windows::Win32::Foundation::PROPERTYKEY)
        -> windows_core::Result<()> { Ok(()) }
}

struct OutputWatch(IMMDeviceEnumerator, IMMNotificationClient);

impl OutputWatch {
    fn attach(devices: &IMMDeviceEnumerator, wake: &crossbeam_channel::Sender<()>) -> windows_core::Result<Self> {
        let callback: IMMNotificationClient = OutputWake(wake.clone()).into();
        unsafe { devices.RegisterEndpointNotificationCallback(&callback)?; }
        Ok(Self(devices.clone(), callback))
    }
}

impl Drop for OutputWatch {
    fn drop(&mut self) {
        unsafe { let _ = self.0.UnregisterEndpointNotificationCallback(&self.1); }
    }
}

// Keep COM callbacks nonblocking. The worker re-reads the current default
// endpoint, so a queued event from disconnected headphones cannot set the HUD.
#[windows_core::implement(IAudioEndpointVolumeCallback)]
struct VolumeWake(crossbeam_channel::Sender<()>);

impl IAudioEndpointVolumeCallback_Impl for VolumeWake_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        let _ = self.0.try_send(());
        Ok(())
    }
}

struct VolumeWatch {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Drop for VolumeWatch {
    fn drop(&mut self) {
        unsafe { let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback); }
    }
}

#[derive(Default)]
struct MasterMonitor {
    id: Option<String>,
    watch: Option<VolumeWatch>,
}

impl MasterMonitor {
    fn sample(&mut self, devices: &IMMDeviceEnumerator, wake: &crossbeam_channel::Sender<()>)
        -> windows_core::Result<(f32, bool, bool)>
    {
        let device = unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole)? };
        let id = crate::audio_output::take_string(unsafe { device.GetId()? })?;
        let same_output = self.id.as_ref() == Some(&id);
        if !same_output {
            self.watch = None;
        }
        let endpoint = if let Some(watch) = &self.watch {
            watch.endpoint.clone()
        } else {
            let endpoint = unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)? };
            let callback: IAudioEndpointVolumeCallback = VolumeWake(wake.clone()).into();
            if unsafe { endpoint.RegisterControlChangeNotify(&callback) }.is_ok() {
                self.watch = Some(VolumeWatch { endpoint: endpoint.clone(), callback });
            }
            endpoint
        };
        let volume = unsafe { endpoint.GetMasterVolumeLevelScalar()? };
        let muted = unsafe { endpoint.GetMute()?.as_bool() };
        self.id = Some(id);
        Ok((volume, muted, same_output))
    }
}

fn audio_interval(activity: ProviderActivity) -> Duration {
    Duration::from_millis(match activity {
        ProviderActivity::Parked => 5000,
        ProviderActivity::Idle => 2000,
        ProviderActivity::Mixer => 400,
        _ => 650,
    })
}

pub fn spawn_audio_workers(
    event_tx: crate::snapshots::Publisher,
    cmd_rx: Receiver<IslandCommand>,
    spectrum: Receiver<bool>,
) {
    // 1) CoreAudio master + per-app session controller thread
    let tx_core = event_tx.clone();
    let (rebind, output_changes) = crossbeam_channel::bounded(1);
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
            let mut activity = ProviderActivity::Idle;
            let (wake, changes) = crossbeam_channel::bounded(1);
            let _outputs = OutputWatch::attach(&enumerator, &wake).ok();
            let mut monitor = MasterMonitor::default();
            let mut last_vol = -1.0f32;
            let mut last_muted = false;
            let mut last_mic = None;
            let mut last_inventory = None;
            let mut inventory_at = Instant::now();

            loop {
                let delay = audio_interval(activity).saturating_sub(last_poll.elapsed());
                let mut changed = false;
                let cmd = crossbeam_channel::select! {
                    recv(cmd_rx) -> cmd => match cmd {
                        Ok(cmd) => Some(cmd),
                        Err(_) => return,
                    },
                    recv(changes) -> _ => { changed = true; None },
                    default(delay) => None,
                };
                for cmd in cmd.into_iter().chain(cmd_rx.try_iter()) {
                    match cmd {
                        IslandCommand::SetActivity(next) => {
                            if next == ProviderActivity::Mixer {
                                inventory_at = Instant::now();
                                last_poll = Instant::now() - Duration::from_secs(5);
                            }
                            activity = next;
                        }
                        IslandCommand::SetAudioOutput(id) => {
                            let result = crate::audio_output::switch(&enumerator, &id).map_err(|err| {
                                tracing::warn!("Audio output switch failed: {err}");
                            });
                            let _ = tx_core.send(IslandEvent::OutputSwitched(result));
                            last_poll = Instant::now() - Duration::from_secs(5);
                            inventory_at = Instant::now();
                        }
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
                                    feedback: false,
                                    volume: clamped,
                                    muted,
                                });
                            }
                        }
                        IslandCommand::ToggleMic | IslandCommand::SetMicMuted(_) => {
                            let action = match cmd {
                                IslandCommand::SetMicMuted(value) => MicAction::Set(value),
                                _ => MicAction::Toggle,
                            };
                            let muted = microphone(&enumerator, action);
                            last_mic = muted;
                            let _ = tx_core.send(IslandEvent::MicUpdated { muted, feedback: true });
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
                                    feedback: false,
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

                let poll = last_poll.elapsed() >= audio_interval(activity);
                if poll {
                    last_poll = Instant::now();
                    let mic = microphone(&enumerator, MicAction::Read);
                    if last_mic != mic {
                        last_mic = mic;
                        let _ = tx_core.send(IslandEvent::MicUpdated { muted: mic, feedback: false });
                    }
                }
                if changed || poll {
                    let had_endpoint = monitor.id.is_some();
                    match monitor.sample(&enumerator, &wake) {
                        Ok((volume, muted, same_output)) => {
                            if !same_output {
                                inventory_at = Instant::now();
                                let _ = rebind.try_send(());
                            }
                            if !same_output || (volume * 100.).round() != (last_vol * 100.).round() || muted != last_muted {
                                last_vol = volume;
                                last_muted = muted;
                                let _ = tx_core.send(IslandEvent::MasterAudioUpdated {
                                    volume, muted, feedback: same_output,
                                });
                            }
                        }
                        Err(_) => {
                            if had_endpoint { let _ = rebind.try_send(()); }
                            monitor = MasterMonitor::default();
                        }
                    }
                }
                if poll {
                    if activity != ProviderActivity::Mixer {
                        continue;
                    }
                    if Instant::now() >= inventory_at {
                        inventory_at = Instant::now() + Duration::from_secs(1);
                        if let Ok(list) = crate::audio_output::enumerate(&enumerator) {
                            if last_inventory.as_ref() != Some(&list) {
                                last_inventory = Some(list.clone());
                                let _ = tx_core.send(IslandEvent::OutputsUpdated(list));
                            }
                        }
                    }
                    let sessions = read_app_sessions(&enumerator);
                    let _ = tx_core.send(IslandEvent::AudioSessionsUpdated(AudioState {
                        master_volume: last_vol.max(0.0),
                        master_muted: last_muted,
                        spectrum: [0.0; 24],
                        sessions,
                    }));
                }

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
            run_loopback_fft_loop(event_tx, spectrum, output_changes);
        })
        .ok();
}

// Resolve the default endpoint for every operation so a headset change never
// causes us to apply a stale cached mute state to a different microphone.
enum MicAction { Read, Toggle, Set(bool) }

fn microphone(enumerator: &IMMDeviceEnumerator, action: MicAction) -> Option<bool> {
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }.ok()?;
    let ep = unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok()?;
    mic_state(action,
        || unsafe { ep.GetMute() }.ok().map(|b| b.as_bool()),
        |mute| unsafe { ep.SetMute(mute, &GUID::zeroed()) }.ok())
}

fn mic_state(action: MicAction, read: impl Fn() -> Option<bool>, write: impl FnOnce(bool) -> Option<()>) -> Option<bool> {
    let muted = read()?;
    let desired = match action {
        MicAction::Read => return Some(muted),
        MicAction::Toggle => !muted,
        MicAction::Set(value) if value == muted => return Some(muted),
        MicAction::Set(value) => value,
    };
    write(desired)?;
    read().filter(|value| *value == desired)
}

#[cfg(test)]
#[test]
fn mic_requires_verified_state_and_never_writes_on_failed_read() {
    use std::cell::Cell;
    let state = Cell::new(false);
    let read = || Some(state.get());
    for expected in [true, false] {
        assert_eq!(mic_state(MicAction::Toggle, read, |next| Some(state.set(next))), Some(expected));
    }
    assert_eq!(mic_state(MicAction::Toggle, read, |_| Some(())), None);
    assert_eq!(mic_state(MicAction::Toggle, || None, |_| panic!()), None);
    assert_eq!(mic_state(MicAction::Read, read, |_| panic!()), Some(false));
    state.set(true);
    assert_eq!(mic_state(MicAction::Set(true), read, |_| panic!()), Some(true));
}

#[cfg(test)]
#[test]
#[ignore = "reads the Windows default microphone mute state without recording or changing it"]
fn live_mic_read_only() {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let available = microphone(&enumerator, MicAction::Read).is_some();
        drop(enumerator);
        windows::Win32::System::Com::CoUninitialize();
        assert!(available, "No readable default microphone");
    }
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
        let name = process_name(pid).map(mixer_name).unwrap_or_else(|| format!("PID {pid}"));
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

fn mixer_name(process: String) -> String {
    let lower = process.to_ascii_lowercase();
    match lower.strip_suffix(".exe").unwrap_or(&lower) {
        "msedge" => "Microsoft Edge",
        "msedgewebview2" => "Edge WebView2",
        "chrome" => "Google Chrome",
        "firefox" => "Mozilla Firefox",
        "brave" => "Brave",
        "opera" => "Opera",
        "coccoc" => "Cốc Cốc",
        "spotify" => "Spotify",
        "discord" => "Discord",
        "vlc" => "VLC",
        "ms-teams" | "teams" => "Microsoft Teams",
        "wmplayer" => "Media Player",
        "applemusic" => "Apple Music",
        _ => return process,
    }.into()
}

#[test]
fn mixer_uses_exact_app_names() {
    assert_eq!(mixer_name("msedge".into()), "Microsoft Edge");
    assert_eq!(mixer_name("CHROME.EXE".into()), "Google Chrome");
    assert_eq!(mixer_name("MyEdgePlayer".into()), "MyEdgePlayer");
}

pub fn process_name(pid: u32) -> Option<String> {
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

fn run_loopback_fft_loop(event_tx: crate::snapshots::Publisher, spectrum: Receiver<bool>, output_changes: Receiver<()>) {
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
    let mut buf = vec![Complex::default(); FFT_N];
    let mut scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
    let mut enabled = false;

    loop {
        if !enabled {
            let Ok(next) = spectrum.recv() else { return };
            enabled = next;
        }
        for next in spectrum.try_iter() {
            enabled = next;
        }
        if !enabled {
            continue;
        }
        let mut ring_pos = 0usize;
        ring.fill(0.0);
        let mut smoothed = [0.0f32; 24];
        // Opening the default device already handles earlier changes.
        let _ = output_changes.try_recv();
        let Some((client, capture, sample_rate, channels, is_float)) = init_loopback(&enumerator)
        else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        if unsafe { client.Start() }.is_err() {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        let mut switched = false;
        'capture: while enabled {
            if output_changes.try_recv().is_ok() {
                switched = true;
                break;
            }
            let mut got_audio = false;
            loop {
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                let hr = unsafe { capture.GetBuffer(&mut ptr, &mut frames, &mut flags, None, None) };
                if hr.is_err() {
                    break 'capture;
                }
                if frames == 0 {
                    break;
                }
                got_audio = true;
                if (flags & 0x2) != 0 || ptr.is_null() {
                    ring.fill(0.0);
                } else {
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
                for (i, sample) in buf.iter_mut().enumerate() {
                    *sample = Complex::new(ring[(ring_pos + i) % FFT_N] * hann[i], 0.0);
                }
                fft.process_with_scratch(&mut buf, &mut scratch);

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
            match spectrum.recv_timeout(Duration::from_millis(28)) {
                Ok(next) => enabled = next,
                Err(RecvTimeoutError::Disconnected) => enabled = false,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }

        let _ = unsafe { client.Stop() };
        let _ = event_tx.send(IslandEvent::SpectrumUpdated([0.0; 24]));
        if enabled && !switched {
            // Device invalidated. Back off before reopening the default endpoint.
            std::thread::sleep(Duration::from_millis(500));
        }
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

#[cfg(test)]
mod activity_tests {
    use super::*;

    #[test]
    fn default_output_wakes_only_for_the_render_console_role() -> windows_core::Result<()> {
        let (wake, changes) = crossbeam_channel::bounded(1);
        let callback: IMMNotificationClient = OutputWake(wake).into();
        unsafe {
            callback.OnDefaultDeviceChanged(eCapture, eConsole, PCWSTR::null())?;
            callback.OnDefaultDeviceChanged(eRender, windows::Win32::Media::Audio::eCommunications, PCWSTR::null())?;
            assert!(changes.is_empty());
            for _ in 0..128 {
                callback.OnDefaultDeviceChanged(eRender, eConsole, PCWSTR::null())?;
            }
        }
        assert_eq!(changes.len(), 1);
        Ok(())
    }

    #[test]
    fn repeated_volume_callbacks_only_queue_one_refresh() {
        let (wake, changes) = crossbeam_channel::bounded(1);
        let callback: IAudioEndpointVolumeCallback = VolumeWake(wake).into();
        let mut data = AUDIO_VOLUME_NOTIFICATION_DATA::default();
        for _ in 0..128 {
            unsafe { callback.OnNotify(&mut data).unwrap(); }
        }
        assert_eq!(changes.len(), 1);
        changes.try_recv().unwrap();
        unsafe { callback.OnNotify(&mut data).unwrap(); }
        assert!(changes.try_recv().is_ok());
    }

    #[test]
    #[ignore = "requires a Windows audio output"]
    fn attach_and_read_default_endpoint_without_changing_volume() -> windows_core::Result<()> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()?; }
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let (wake, _changes) = crossbeam_channel::bounded(1);
        for _ in 0..3 {
            let _outputs = OutputWatch::attach(&devices, &wake)?;
            let mut monitor = MasterMonitor::default();
            let (volume, _, feedback) = monitor.sample(&devices, &wake)?;
            assert!(!feedback && (0.0..=1.0).contains(&volume));
            assert!(monitor.watch.is_some());
            assert!(monitor.sample(&devices, &wake)?.2);
        }
        drop(devices);
        unsafe { windows::Win32::System::Com::CoUninitialize(); }
        Ok(())
    }

    #[test]
    fn mixer_polls_fastest_and_hidden_overlay_backs_off() {
        use ProviderActivity::*;
        assert!(audio_interval(Mixer) < audio_interval(Active));
        assert!(audio_interval(Spectrum) < audio_interval(Idle));
        assert!(audio_interval(Idle) < audio_interval(Parked));
    }
}
