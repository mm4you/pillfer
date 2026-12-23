use island_core::BrightnessState;
use windows::Win32::System::{Com::*, Variant::VARIANT, Wmi::*};
use windows_core::{BSTR, PCWSTR, w};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};

// Only one monitor call in flight. A slow DDC/CI or WMI call must never
// queue a replay of the whole drag or block clipboard and OCR commands.
pub(crate) fn start(
    rt: &tokio::runtime::Handle,
    events: crossbeam_channel::Sender<island_core::IslandEvent>,
) -> tokio::sync::watch::Sender<(u64, u8, u64)> {
    start_with(rt, events, query_brightness, set_brightness)
}

fn start_with(
    rt: &tokio::runtime::Handle,
    events: crossbeam_channel::Sender<island_core::IslandEvent>,
    query: fn() -> BrightnessState,
    write: fn(u8) -> BrightnessState,
) -> tokio::sync::watch::Sender<(u64, u8, u64)> {
    let (levels, mut pending) = tokio::sync::watch::channel((0, 0, 0));
    rt.spawn(async move {
        use island_core::IslandEvent::BrightnessUpdated;
        // Revision zero starts with a read on the first visit to the mixer.
        // A subsequent visit only reads if the last write was already consumed.
        let mut handled = 0;
        while pending.changed().await.is_ok() {
            let (revision, target, ticket) = *pending.borrow_and_update();
            let next = tokio::time::Instant::now() + std::time::Duration::from_millis(80);
            let refresh = revision == handled;
            handled = revision;
            let result = tokio::task::spawn_blocking(move || {
                if refresh { query() } else { write(target) }
            }).await.unwrap_or_default();
            let _ = events.send(BrightnessUpdated(revision, ticket, result));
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
    assert!(matches!(read(), BrightnessUpdated(0, 0, _)));
    levels.send_replace((1, 80, 0));
    assert!(matches!(read(), BrightnessUpdated(1, 0, _)));
    for id in 2..=1000 {
        levels.send_replace((id, (id % 101) as u8, 0));
    }
    levels.send_modify(|v| v.2 = 1);
    assert!(matches!(read(), BrightnessUpdated(1000, 1, BrightnessState { level: 91, .. })));
    levels.send_modify(|v| v.2 = 2);
    assert!(matches!(read(), BrightnessUpdated(1000, 2, BrightnessState { supported: false, .. })));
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

// The worker runs on a blocking pool. Scope all COM references to this
// apartment and release them before balancing CoInitializeEx.
fn with_wmi<T>(action: impl FnOnce(&IWbemServices) -> Option<T>) -> Option<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { CoUninitialize() }; }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let service = locator.ConnectServer(
            &r"ROOT\WMI".into(), &empty, &empty, &empty, 0, &empty, None,
        ).ok()?;
        // RPC_C_AUTHN_DEFAULT and RPC_C_AUTHZ_DEFAULT use the local COM defaults.
        CoSetProxyBlanket(&service, u32::MAX, u32::MAX, PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        action(&service)
    }
}

fn active_display(service: &IWbemServices, class: &str) -> Option<IWbemClassObject> {
    unsafe {
        let query = format!("SELECT * FROM {class} WHERE Active = TRUE");
        let rows = service.ExecQuery(&"WQL".into(), &BSTR::from(query.as_str()),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).ok()?;
        let mut row = [None];
        let mut count = 0;
        rows.Next(1000, &mut row, &mut count).ok().ok()?;
        row[0].take()
    }
}

fn property(row: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { row.Get(name, 0, &mut value, None, None).ok()?; }
    Some(value)
}

fn query_wmi() -> Option<u8> {
    with_wmi(|service| {
        let row = active_display(service, "WmiMonitorBrightness")?;
        let value = property(&row, w!("CurrentBrightness"))?;
        Some(u32::try_from(&value).ok()?.min(100) as u8)
    })
}

fn brightness_args(service: &IWbemServices, level: u8) -> Option<(BSTR, IWbemClassObject)> {
    let class = "WmiMonitorBrightnessMethods";
    let row = active_display(service, class)?;
    let path = BSTR::try_from(&property(&row, w!("__PATH"))?).ok()?;
    unsafe {
        let mut definition = None;
        service.GetObject(&class.into(), WBEM_FLAG_RETURN_WBEM_COMPLETE, None,
            Some(&mut definition), None).ok()?;
        let mut signature = None;
        definition?.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut()).ok()?;
        let args = signature?.SpawnInstance(0).ok()?;
        args.Put(w!("Timeout"), 0, &VARIANT::from(1i32), 0).ok()?;
        args.Put(w!("Brightness"), 0, &VARIANT::from(level.min(100)), 0).ok()?;
        Some((path, args))
    }
}

fn set_wmi(level: u8) -> bool {
    with_wmi(|service| {
        let (path, args) = brightness_args(service, level)?;
        let mut response = None;
        unsafe {
            service.ExecMethod(&path, &"WmiSetBrightness".into(), WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None, &args, Some(&mut response), None).ok()?;
        }
        let status = property(&response?, w!("ReturnValue"))?;
        Some(u32::try_from(&status).ok()? == 0)
    }).unwrap_or(false)
}

#[test]
#[ignore = "requires a WMI laptop panel, reads brightness and prepares arguments without executing them"]
fn read_active_panel_without_writing() {
    let start = std::time::Instant::now();
    let level = query_wmi().expect("active panel");
    eprintln!("WMI read: {level}% in {:?}", start.elapsed());
    with_wmi(|service| {
        for requested in [0, level, 100, 255] {
            let (path, args) = brightness_args(service, requested)?;
            assert!(!path.is_empty());
            for (name, expected) in [(w!("Brightness"), requested.min(100)), (w!("Timeout"), 1)] {
                assert_eq!(u32::try_from(&property(&args, name)?).ok()?, u32::from(expected));
            }
        }
        Some(())
    }).expect("WMI method signature");
}
