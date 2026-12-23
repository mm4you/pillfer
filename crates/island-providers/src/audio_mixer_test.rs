use super::*;
use anyhow::{Result, ensure};
use island_core::audio_output::OutputPanel;
use std::process::{Child, Command, Stdio};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_STREAMFLAGS_NOPERSIST, IAudioRenderClient,
};
use windows::Win32::System::Com::{CoCreateGuid, CoUninitialize};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

// Use separate processes because the production mixer groups sessions by PID.
// Silent buffers and a disposable session GUID never change saved app levels.
fn new_session(devices: &IMMDeviceEnumerator) -> Result<IAudioClient> {
    let endpoint = unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole)? };
    let client: IAudioClient = unsafe { endpoint.Activate(CLSCTX_ALL, None)? };
    let guid = unsafe { CoCreateGuid()? };
    let format = unsafe { client.GetMixFormat()? };
    let result = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_NOPERSIST,
            1_000_000,
            0,
            format,
            Some(&guid),
        )
    };
    unsafe { CoTaskMemFree(Some(format.cast())) };
    result?;
    Ok(client)
}

fn silent_stream(devices: &IMMDeviceEnumerator) -> Result<()> {
    // An initialized but unstarted session belongs to the same PID. A write
    // for the active row must not change this other session's stored level.
    let idle = new_session(devices)?;
    let volume: ISimpleAudioVolume = unsafe { idle.GetService()? };
    unsafe {
        volume.SetMasterVolume(0.41, &GUID::zeroed())?;
        volume.SetMute(true, &GUID::zeroed())?;
    }
    let mut clients = Vec::new();
    for (level, muted) in [(0.83, true), (0.37, false)] {
        let client = new_session(devices)?;
        let control: ISimpleAudioVolume = unsafe { client.GetService()? };
        unsafe {
            control.SetMasterVolume(level, &GUID::zeroed())?;
            control.SetMute(muted, &GUID::zeroed())?;
        }
        let render: IAudioRenderClient = unsafe { client.GetService()? };
        let size = unsafe { client.GetBufferSize()? };
        clients.push((client, render, size));
    }
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_line(&mut String::new());
        let _ = tx.send(());
    });
    let start = Instant::now();
    let mut started = false;
    loop {
        for (client, render, size) in &clients {
            unsafe {
                let frames = size.saturating_sub(client.GetCurrentPadding()?);
                if frames > 0 {
                    render.GetBuffer(frames)?;
                    render.ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                }
                if !started {
                    client.Start()?;
                }
            }
        }
        started = true;
        if rx.recv_timeout(Duration::from_millis(15)).is_ok() || start.elapsed().as_secs() >= 15 {
            break;
        }
    }
    for (client, _, _) in &clients {
        unsafe { client.Stop()? };
    }
    ensure!(unsafe { volume.GetMute()? }.as_bool(), "inactive session unmuted");
    ensure!(
        (unsafe { volume.GetMasterVolume()? } - 0.41).abs() < 0.001,
        "inactive session was changed"
    );
    Ok(())
}

struct Stream(Child);
impl Stream {
    fn finish(&mut self) -> Result<()> {
        drop(self.0.stdin.take());
        ensure!(self.0.wait()?.success(), "silent client failed");
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[test]
#[ignore = "starts four temporary silent WASAPI clients on the default output"]
fn live_mixer_pages() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _apartment = Apartment;
    let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    const CHILD: &str = "PILLFER_TEST_SILENT_CLIENT";
    if std::env::var_os(CHILD).is_some() {
        return silent_stream(&devices);
    }
    let mut streams = Vec::new();
    for _ in 0..4 {
        let child = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "audio::mixer_test::live_mixer_pages",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        streams.push(Stream(child));
    }
    let read = |until: &dyn Fn(&[AppAudioSession]) -> bool| -> Result<Vec<AppAudioSession>> {
        let start = Instant::now();
        loop {
            let rows: Vec<_> = read_app_sessions(&devices)
                .into_iter()
                .filter(|row| streams.iter().any(|s| s.0.id() == row.pid))
                .collect();
            if until(&rows) {
                return Ok(rows);
            }
            ensure!(
                start.elapsed().as_secs() < 3,
                "mixer timeout with {} test rows",
                rows.len()
            );
            std::thread::sleep(Duration::from_millis(30));
        }
    };
    let initial = read(&|rows| rows.len() == 4
        && rows.iter().all(|s| !s.muted && (s.volume - 0.37).abs() < 0.001))?;
    let (wake, _changes) = crossbeam_channel::bounded(1);
    let mut monitor = MasterMonitor::default();
    monitor.sample(&devices, &wake)?;
    let previous = monitor.route;
    monitor.unbind();
    monitor.sample(&devices, &wake)?;
    ensure!(monitor.device_for(&devices, previous).is_none(), "stale session write accepted");
    let mut panel = OutputPanel::default();
    panel.next_apps(initial.len());
    let target = initial[panel.app_page(initial.len()) * OutputPanel::APP_ROWS].pid;
    let device = monitor.device_for(&devices, monitor.route)
        .ok_or_else(|| anyhow::anyhow!("default output changed during test"))?;
    // Inspect both streams independently. The merged row alone could mask a missed write.
    let check_streams = |levels: [f32; 2], muted: bool| {
        let mut actual = Vec::new();
        update_app_sessions(&device, target, |v| unsafe {
            assert_eq!(v.GetMute().unwrap().as_bool(), muted);
            actual.push(v.GetMasterVolume().unwrap());
        });
        actual.sort_by(f32::total_cmp);
        assert_eq!(actual.len(), 2);
        for (level, expected) in actual.into_iter().zip(levels) {
            assert!((level - expected).abs() < 0.001);
        }
    };
    for muted in [true, false] {
        set_app_session_mute(&device, target, muted);
        let rows = read(&|rows| rows.len() == 4 && rows.iter().any(|s|
            s.pid == target && s.muted == muted && (s.volume - 0.83).abs() < 0.001))?;
        check_streams([0.37, 0.83], muted);
        for (before, after) in initial.iter().zip(rows) {
            assert_eq!(before.pid, after.pid);
            if before.pid != target {
                assert_eq!(before.muted, after.muted);
                assert_eq!(before.volume, after.volume);
            }
        }
    }
    for level in [0.27, 0.73] {
        let mut drag = (1u16..=1000).map(|step| IslandCommand::SetAppVolume {
            route: monitor.route,
            pid: target,
            volume: level * (step as f32 / 1000.),
        });
        let mut writes = 0;
        while drag.len() != 0 {
            for cmd in audio_batch(&mut drag) {
                let IslandCommand::SetAppVolume { pid, volume, route } = cmd else {
                    unreachable!()
                };
                assert_eq!(pid, target);
                let device = monitor.device_for(&devices, route)
                    .ok_or_else(|| anyhow::anyhow!("default output changed during test"))?;
                set_app_session_volume(&device, pid, volume);
                writes += 1;
            }
        }
        assert_eq!(writes, 16);
        check_streams([level, level], false);
        let rows = read(&|rows| {
            rows.len() == 4
                && rows
                    .iter()
                    .any(|s| s.pid == target && (s.volume - level).abs() < 0.001)
        })?;
        for (before, after) in initial.iter().zip(rows) {
            assert_eq!(before.pid, after.pid);
            assert_eq!(before.muted, after.muted);
            if before.pid != target {
                assert_eq!(before.volume, after.volume);
            }
        }
    }
    let index = streams.iter().position(|s| s.0.id() == target).unwrap();
    streams.remove(index).finish()?;
    let start = Instant::now();
    loop {
        let rows = read_app_sessions(&devices);
        if !rows.iter().any(|row| row.pid == target) {
            let count = rows
                .iter()
                .filter(|row| streams.iter().any(|s| s.0.id() == row.pid))
                .count();
            assert_eq!(count, 3);
            panel.refresh_apps(count);
            assert_eq!(panel.app_page(count), 0);
            break;
        }
        ensure!(
            start.elapsed().as_secs() < 3,
            "closed session remained active"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    for stream in &mut streams {
        stream.finish()?;
    }
    Ok(())
}
