use island_core::BrightnessState;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// Only one monitor call in flight. A slow DDC/CI or WMI call must never
// queue a replay of the whole drag or block clipboard and OCR commands.
pub(crate) fn start(
    rt: &tokio::runtime::Handle,
    events: crossbeam_channel::Sender<island_core::IslandEvent>,
) -> tokio::sync::watch::Sender<(u64, u8)> {
    start_with(rt, events, query_brightness, set_brightness)
}

fn start_with(
    rt: &tokio::runtime::Handle,
    events: crossbeam_channel::Sender<island_core::IslandEvent>,
    query: fn() -> BrightnessState,
    write: fn(u8) -> BrightnessState,
) -> tokio::sync::watch::Sender<(u64, u8)> {
    let (levels, mut pending) = tokio::sync::watch::channel((0, 0));
    rt.spawn(async move {
        use island_core::IslandEvent::BrightnessUpdated;
        // Revision zero starts with a read on the first visit to the mixer.
        // A subsequent visit only reads if the last write was already consumed.
        let mut handled = 0;
        while pending.changed().await.is_ok() {
            let (revision, target) = *pending.borrow_and_update();
            let next = tokio::time::Instant::now() + std::time::Duration::from_millis(80);
            let refresh = revision == handled;
            handled = revision;
            if let Ok(result) = tokio::task::spawn_blocking(move || {
                if refresh { query() } else { write(target) }
            }).await {
                let _ = events.send(BrightnessUpdated(revision, result));
            }
            tokio::time::sleep_until(next).await;
        }
    });
    levels
}

#[test]
fn slow_monitor_skips_intermediate_drag_values() {
    use island_core::IslandEvent::BrightnessUpdated;
    use std::time::Duration;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_time().build().unwrap();
    let (tx, rx) = crossbeam_channel::unbounded();
    let levels = start_with(rt.handle(), tx, BrightnessState::default, |level| {
        BrightnessState { supported: true, level }
    });
    let read = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    levels.send_modify(|_| {});
    assert!(matches!(read(), BrightnessUpdated(0, _)));
    levels.send_replace((1, 80));
    assert!(matches!(read(), BrightnessUpdated(1, _)));
    for id in 2..=1000 {
        levels.send_replace((id, (id % 101) as u8));
    }
    levels.send_modify(|_| {});
    assert!(matches!(read(), BrightnessUpdated(1000, BrightnessState { level: 91, .. })));
    levels.send_modify(|_| {});
    assert!(matches!(read(), BrightnessUpdated(1000, BrightnessState { supported: false, .. })));
}

pub fn query_brightness() -> BrightnessState {
    if let Some(level) = query_ddcci() {
        return BrightnessState {
            supported: true,
            level,
        };
    }
    if let Some(level) = query_wmi() {
        return BrightnessState {
            supported: true,
            level,
        };
    }
    BrightnessState {
        supported: false,
        level: 80,
    }
}

pub fn set_brightness(level: u8) -> BrightnessState {
    let target = level.min(100);
    if set_ddcci(target) {
        return BrightnessState {
            supported: true,
            level: target,
        };
    }
    if set_wmi(target) {
        return BrightnessState {
            supported: true,
            level: target,
        };
    }
    BrightnessState {
        supported: false,
        level: target,
    }
}

fn query_ddcci() -> Option<u8> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).ok()?;
        if count == 0 {
            return None;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            return None;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok = GetMonitorBrightness(
            mons[0].hPhysicalMonitor,
            &mut min_b,
            &mut cur_b,
            &mut max_b,
        ) != 0;
        let _ = DestroyPhysicalMonitors(&mons);
        if ok && max_b > min_b {
            let pct = (((cur_b.saturating_sub(min_b)) as f32 / (max_b - min_b) as f32) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            Some(pct)
        } else {
            None
        }
    }
}

fn set_ddcci(level: u8) -> bool {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            return false;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let mut applied = false;
        if GetMonitorBrightness(
            mons[0].hPhysicalMonitor,
            &mut min_b,
            &mut cur_b,
            &mut max_b,
        ) != 0
            && max_b > min_b
        {
            let target = min_b + ((max_b - min_b) as f32 * (level as f32 / 100.0)).round() as u32;
            applied = SetMonitorBrightness(mons[0].hPhysicalMonitor, target.clamp(min_b, max_b)) != 0;
        }
        let _ = DestroyPhysicalMonitors(&mons);
        applied
    }
}

fn query_wmi() -> Option<u8> {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty CurrentBrightness)",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    s.trim().parse::<u8>().ok().map(|v| v.min(100))
}

fn set_wmi(level: u8) -> bool {
    let cmd = format!(
        "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1) | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{ Timeout = 1; Brightness = {} }} | Out-Null",
        level.min(100)
    );
    Command::new("powershell")
        .args(["-NoProfile", "-Command", &cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}
