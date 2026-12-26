use island_core::BrightnessState;
use island_core::bus::BrightnessDisplay;
use windows::Win32::System::{Com::*, Variant::VARIANT, Wmi::*};
use windows_core::{BSTR, PCWSTR, w};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW, HMONITOR, GetMonitorInfoW, MONITORINFOEXW};
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;

#[derive(Clone, Default)]
pub(crate) struct Request {
    pub revision: u64,
    pub level: Option<u8>,
    ticket: u64,
    display: Option<BrightnessDisplay>,
}

impl Request {
    pub fn refresh(&mut self, ticket: u64, display: BrightnessDisplay) {
        if self.display.as_ref() != Some(&display) {
            self.level = None;
            self.display = Some(display);
        }
        self.ticket = ticket;
    }
}

// Only one monitor call in flight. A slow DDC/CI or WMI call must never
// queue a replay of the whole drag or block clipboard and OCR commands.
pub(crate) fn start(
    rt: &tokio::runtime::Handle,
    events: crossbeam_channel::Sender<island_core::IslandEvent>,
) -> tokio::sync::watch::Sender<Request> {
    start_with(rt, events, query_brightness, set_brightness)
}

fn start_with(
    rt: &tokio::runtime::Handle,
    events: crossbeam_channel::Sender<island_core::IslandEvent>,
    query: fn(&BrightnessDisplay) -> BrightnessState,
    write: fn(&BrightnessDisplay, u8) -> BrightnessState,
) -> tokio::sync::watch::Sender<Request> {
    let (levels, mut pending) = tokio::sync::watch::channel(Request::default());
    rt.spawn(async move {
        use island_core::IslandEvent::BrightnessUpdated;
        // Revision zero starts with a read on the first visit to the mixer.
        // A subsequent visit only reads if the last write was already consumed.
        let mut handled = 0;
        while pending.changed().await.is_ok() {
            let Request { revision, level, ticket, display } = pending.borrow_and_update().clone();
            let next = tokio::time::Instant::now() + std::time::Duration::from_millis(80);
            let write_level = level.filter(|_| revision != handled);
            handled = revision;
            let result = tokio::task::spawn_blocking(move || {
                let Some(display) = display else { return BrightnessState::default() };
                match write_level {
                    Some(level) => write(&display, level),
                    None => query(&display),
                }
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
    let display = BrightnessDisplay { handle: 1, name: "first".into(), only_display: false };
    let other = BrightnessDisplay { handle: 2, name: "second".into(), only_display: false };
    let levels = start_with(rt.handle(), tx,
        |display| BrightnessState { supported: false, level: display.handle as u8 },
        |display, level| BrightnessState { supported: display.handle == 1, level },
    );
    let write = |revision, level| levels.send_modify(|request| {
        request.revision = revision;
        request.level = Some(level);
    });
    let read = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    levels.send_modify(|request| request.refresh(0, display.clone()));
    assert!(matches!(read(), BrightnessUpdated(0, 0, BrightnessState { supported: false, level: 1 })));
    write(1, 80);
    assert!(matches!(read(), BrightnessUpdated(1, 0, BrightnessState { supported: true, level: 80 })));
    for id in 2..=1000 {
        write(id, (id % 101) as u8);
    }
    levels.send_modify(|request| request.refresh(1, display));
    assert!(matches!(read(), BrightnessUpdated(1000, 1, BrightnessState { level: 91, .. })));
    levels.send_modify(|request| {
        request.revision = 1001;
        request.level = Some(100);
        request.refresh(2, other);
    });
    assert!(matches!(read(), BrightnessUpdated(1001, 2, BrightnessState { supported: false, level: 2 })));
    write(1002, 55);
    assert!(matches!(read(), BrightnessUpdated(1002, 2, BrightnessState { supported: false, level: 55 })));
}

fn query_brightness(display: &BrightnessDisplay) -> BrightnessState {
    let Some(monitor) = active_monitor(display) else { return BrightnessState::default() };
    query_ddcci(monitor)
        .or_else(|| query_wmi(display))
        .map_or_else(BrightnessState::default, |level| BrightnessState { supported: true, level })
}

fn set_brightness(display: &BrightnessDisplay, level: u8) -> BrightnessState {
    let target = level.min(100);
    let Some(monitor) = active_monitor(display) else { return BrightnessState::default() };
    BrightnessState {
        supported: set_ddcci(monitor, target) || set_wmi(display, target),
        level: target,
    }
}

fn active_monitor(display: &BrightnessDisplay) -> Option<HMONITOR> {
    let monitor = HMONITOR(display.handle as *mut _);
    (monitor_name(monitor)?.as_str() == display.name).then_some(monitor)
}

fn monitor_name(monitor: HMONITOR) -> Option<String> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
    Some(String::from_utf16_lossy(&info.szDevice[..len]))
}

fn query_ddcci(hmon: HMONITOR) -> Option<u8> {
    unsafe {
        let mut count = 0u32;
        GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).ok()?;
        if count != 1 {
            return None;
        }
        let mut mons = [PHYSICAL_MONITOR::default()];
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

fn set_ddcci(hmon: HMONITOR, level: u8) -> bool {
    unsafe {
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count != 1 {
            return false;
        }
        let mut mons = [PHYSICAL_MONITOR::default()];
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

fn monitor_instance(interface: &str) -> Option<String> {
    let mut parts = interface.strip_prefix(r"\\?\")?.split('#');
    let (bus, model, instance) = (parts.next()?, parts.next()?, parts.next()?);
    (bus.eq_ignore_ascii_case("DISPLAY") && !model.is_empty() && !instance.is_empty())
        .then(|| format!("{bus}\\{model}\\{instance}"))
}

fn wmi_target(display: &BrightnessDisplay) -> Option<Option<String>> {
    let name: Vec<_> = display.name.encode_utf16().chain([0]).collect();
    let device = |index| {
        let mut row = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        unsafe { EnumDisplayDevicesW(PCWSTR(name.as_ptr()), index, &mut row, EDD_GET_DEVICE_INTERFACE_NAME) }
            .as_bool().then_some(row)
    };
    if device(1).is_some() {
        return None;
    }
    let instance = device(0).and_then(|row| {
        let path = String::from_utf16_lossy(&row.DeviceID);
        monitor_instance(path.trim_end_matches('\0'))
    });
    (instance.is_some() || display.only_display).then_some(instance)
}

fn instance_matches(wmi: &str, monitor: &str) -> bool {
    wmi.eq_ignore_ascii_case(monitor)
        || wmi.rsplit_once('_').is_some_and(|(base, suffix)| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
                && base.eq_ignore_ascii_case(monitor)
        })
}

fn active_display(service: &IWbemServices, class: &str, target: Option<&str>) -> Option<IWbemClassObject> {
    unsafe {
        let query = format!("SELECT * FROM {class} WHERE Active = TRUE");
        let rows = service.ExecQuery(&"WQL".into(), &BSTR::from(query.as_str()),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).ok()?;
        let mut selected = None;
        loop {
            let mut row = [None];
            let mut count = 0;
            rows.Next(1000, &mut row, &mut count).ok().ok()?;
            if count == 0 { return selected; }
            let row = row[0].take()?;
            let matches = target.is_none_or(|target| {
                property(&row, w!("InstanceName"))
                    .and_then(|value| BSTR::try_from(&value).ok())
                    .is_some_and(|name| instance_matches(&name.to_string(), target))
            });
            if matches && selected.replace(row).is_some() {
                return None;
            }
        }
    }
}

fn property(row: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { row.Get(name, 0, &mut value, None, None).ok()?; }
    Some(value)
}

fn query_wmi(display: &BrightnessDisplay) -> Option<u8> {
    let target = wmi_target(display)?;
    with_wmi(|service| {
        let row = active_display(service, "WmiMonitorBrightness", target.as_deref())?;
        let value = property(&row, w!("CurrentBrightness"))?;
        Some(u32::try_from(&value).ok()?.min(100) as u8)
    })
}

fn brightness_args(service: &IWbemServices, target: Option<&str>, level: u8) -> Option<(BSTR, IWbemClassObject)> {
    let class = "WmiMonitorBrightnessMethods";
    let row = active_display(service, class, target)?;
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

fn set_wmi(display: &BrightnessDisplay, level: u8) -> bool {
    let Some(target) = wmi_target(display) else { return false };
    with_wmi(|service| {
        let (path, args) = brightness_args(service, target.as_deref(), level)?;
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
fn monitor_paths_match_only_the_same_wmi_display() {
    let id = monitor_instance(r"\\?\DISPLAY#ABC1234#4&123&0&UID256#{test-guid}").unwrap();
    assert!(instance_matches(r"DISPLAY\abc1234\4&123&0&UID256_0", &id));
    assert!(!instance_matches(r"DISPLAY\abc1234\4&123&0&UID257_0", &id));
    assert!(!instance_matches(r"DISPLAY\abc1234\4&123&0&UID256_other", &id));
}

#[test]
#[ignore = "requires a WMI laptop panel, reads brightness and prepares arguments without executing them"]
fn read_active_panel_without_writing() {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let display = BrightnessDisplay {
        handle: monitor.0 as isize, name: monitor_name(monitor).expect("display"), only_display: true,
    };
    let target = wmi_target(&display).expect("WMI display target");
    let start = std::time::Instant::now();
    let level = query_wmi(&display).expect("active panel");
    eprintln!("WMI read: {level}% in {:?}", start.elapsed());
    with_wmi(|service| {
        for requested in [0, level, 100, 255] {
            let (path, args) = brightness_args(service, target.as_deref(), requested)?;
            assert!(!path.is_empty());
            for (name, expected) in [(w!("Brightness"), requested.min(100)), (w!("Timeout"), 1)] {
                assert_eq!(u32::try_from(&property(&args, name)?).ok()?, u32::from(expected));
            }
        }
        Some(())
    }).expect("WMI method signature");
}
