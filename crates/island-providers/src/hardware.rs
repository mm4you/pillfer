use crossbeam_channel::{Receiver, Sender, bounded};
use island_core::hardware::{Drive, Stats};
use std::{
    collections::HashMap,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
    System::{
        IO::DeviceIoControl,
        Ioctl::*,
        Performance::*,
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
        WindowsProgramming::DRIVE_FIXED,
    },
};

pub struct Monitor {
    pub stats: Stats,
    rx: Receiver<Stats>,
    stop: Sender<()>,
}
impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}
impl Monitor {
    pub fn open() -> Self { Self::start(false) }
    pub fn quick() -> Self { Self::start(true) }
    fn start(quick: bool) -> Self {
        let (tx, rx) = bounded(1);
        let (stop, quit) = bounded(1);
        let _ = std::thread::Builder::new()
            .name("pillfer-hardware".into())
            .spawn(move || {
                let mut gpu = Gpu::new();
                let mut previous = None;
                let mut drives = Vec::new();
                let mut temps = (None, None);
                let mut cycle = 0u32;
                while quit.is_empty() {
                    let sample = Counters::sample(!quick);
                    let mut stats = Stats {
                        memory: memory(),
                        gpu: gpu.as_ref().and_then(Gpu::usage),
                        ..Stats::default()
                    };
                    if let Some(prev) = previous.as_ref() {
                        sample.delta(prev, &mut stats);
                    }
                    previous = Some(sample);
                    if !quick && cycle % 5 == 0 {
                        drives = disks();
                        temps = temperatures();
                    }
                    stats.cpu_temp = temps.0;
                    stats.gpu_temp = temps.1;
                    stats.drives = drives.clone();
                    if tx.try_send(stats).is_err() && tx.is_empty() {
                        break;
                    }
                    cycle = cycle.wrapping_add(1);
                    let interval = if quick && cycle == 1 { Duration::from_millis(250) } else { Duration::from_secs(1) };
                    if quit.recv_timeout(interval).is_ok() {
                        break;
                    }
                }
                drop(gpu.take());
            });
        Self {
            stats: Stats::default(),
            rx,
            stop,
        }
    }

    pub fn poll(&mut self) -> bool {
        if let Ok(next) = self.rx.try_recv() {
            self.stats = next;
            true
        } else {
            false
        }
    }
}

fn memory() -> Option<(u64, u64)> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 || m.ullTotalPhys == 0 {
        return None;
    }
    Some((
        m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        m.ullTotalPhys,
    ))
}

struct Counters {
    time: Instant,
    cpu: Option<(u64, u64)>,
    net: HashMap<u32, (u64, u64)>,
}
impl Counters {
    fn sample(network: bool) -> Self {
        let mut net = HashMap::new();
        let mut table = null_mut();
        unsafe {
            if network && GetIfTable2(&mut table) == 0 && !table.is_null() {
                let rows = std::slice::from_raw_parts(
                    std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
                    (*table).NumEntries as usize,
                );
                for row in rows {
                    if row.OperStatus == IfOperStatusUp
                        && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
                    {
                        net.insert(row.InterfaceIndex, (row.InOctets, row.OutOctets));
                    }
                }
                FreeMibTable(table.cast());
            }
        }
        let mut idle = FILETIME::default();
        let mut kernel = idle;
        let mut user = idle;
        let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
        let cpu = (unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0)
            .then(|| (ticks(idle), ticks(kernel) + ticks(user)));
        Self {
            time: Instant::now(),
            cpu,
            net,
        }
    }
    fn delta(&self, prev: &Self, stats: &mut Stats) {
        if let (Some((i, t)), Some((oi, ot))) = (self.cpu, prev.cpu) {
            let total = t.saturating_sub(ot);
            if total > 0 && i >= oi {
                stats.cpu = Some(100. * total.saturating_sub(i - oi) as f64 / total as f64);
            }
        }
        let elapsed = self.time.saturating_duration_since(prev.time).as_secs_f64();
        if elapsed <= 0. {
            return;
        }
        for (index, &(rx, tx)) in &self.net {
            if let Some(&(pr, pt)) = prev.net.get(index) {
                if rx < pr || tx < pt {
                    continue;
                }
                let (down, up) = stats.network.get_or_insert((0., 0.));
                *down += (rx - pr) as f64 / elapsed / 1e6;
                *up += (tx - pt) as f64 / elapsed / 1e6;
            }
        }
    }
}

struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Gpu {
    fn new() -> Option<Self> {
        let mut query = null_mut();
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut gpu = Self {
            query,
            counter: null_mut(),
        };
        let name = windows_sys::w!(r"\GPU Engine(*)\Utilization Percentage");
        if unsafe { PdhAddEnglishCounterW(query, name, 0, &mut gpu.counter) } != 0 {
            return None;
        }
        Some(gpu)
    }
    fn usage(&self) -> Option<f64> {
        let (mut bytes, mut count) = (0, 0);
        unsafe {
            if PdhCollectQueryData(self.query) != 0
                || PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut bytes,
                    &mut count,
                    null_mut(),
                ) != PDH_MORE_DATA
                || bytes > 16 * 1024 * 1024
            {
                return None;
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let data = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                data,
            ) != 0
                || count as usize * size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() > buffer.len() * 8
            {
                return None;
            }
            let mut engines = HashMap::new();
            for item in std::slice::from_raw_parts(data, count as usize) {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                    continue;
                }
                let name = windows_core::PCWSTR(item.szName).to_string().ok()?;
                let Some((_, engine)) = name.split_once("_luid_") else {
                    continue;
                };
                let load = item.FmtValue.Anonymous.doubleValue;
                if load.is_finite() {
                    *engines.entry(engine.to_owned()).or_insert(0.) += load;
                }
            }
            engines
                .into_values()
                .reduce(f64::max)
                .map(|n| n.clamp(0., 100.))
        }
    }
}

fn disks() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    let mut list = Vec::new();
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let root = [letter as u16, 58, 92, 0];
        let (mut total, mut free) = (0, 0);
        unsafe {
            if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED
                || GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &mut total, &mut free) == 0
                || total == 0
            {
                continue;
            }
        }
        let mut drive = Drive {
            letter,
            total,
            used: total.saturating_sub(free),
            ..Default::default()
        };
        if let Ok(file) = std::fs::OpenOptions::new()
            .access_mode(0)
            .read(true)
            .open(format!(r"\\.\{letter}:"))
        {
            let query = |id| {
                let mut q = STORAGE_PROPERTY_QUERY::default();
                q.PropertyId = id;
                let mut data = [0u64; 128];
                let mut n = 0;
                let ok = unsafe {
                    DeviceIoControl(
                        file.as_raw_handle(),
                        IOCTL_STORAGE_QUERY_PROPERTY,
                        std::ptr::addr_of!(q).cast(),
                        size_of_val(&q) as u32,
                        data.as_mut_ptr().cast(),
                        size_of_val(&data) as u32,
                        &mut n,
                        null_mut(),
                    )
                };
                (ok != 0).then_some((data, n as usize))
            };
            if let Some((data, n)) = query(StorageDeviceSeekPenaltyProperty) {
                if n >= 9 {
                    drive.solid = Some(data[1] & 255 == 0);
                }
            }
            if let Some((data, n)) = query(StorageDeviceTemperatureProperty) {
                if n >= size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
                    let info =
                        unsafe { &*data.as_ptr().cast::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() };
                    let v = info.TemperatureInfo[0].Temperature;
                    if info.InfoCount > 0 && (1..=130).contains(&v) {
                        drive.temp = Some(v);
                    }
                }
            }
        }
        list.push(drive);
    }
    list
}

fn temperatures() -> (Option<i16>, Option<i16>) {
    use windows::Win32::System::{Com::*, Variant::VARIANT, Wmi::*};
    use windows_core::{BSTR, w};
    let mut cpu = None;
    let mut gpu = None;
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
            if let Ok(locator) =
                CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER)
            {
                for provider in [r"ROOT\LibreHardwareMonitor", r"ROOT\OpenHardwareMonitor"] {
                    let empty = BSTR::new();
                    let Ok(service) = locator.ConnectServer(
                        &provider.into(),
                        &empty,
                        &empty,
                        &empty,
                        0,
                        &empty,
                        None,
                    ) else {
                        continue;
                    };
                    let Ok(rows) = service.ExecQuery(
                        &"WQL".into(),
                        &"SELECT Identifier, Value FROM Sensor WHERE SensorType='Temperature'"
                            .into(),
                        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                        None,
                    ) else {
                        continue;
                    };
                    for _ in 0..128 {
                        let mut row = [None];
                        let mut count = 0;
                        if rows.Next(100, &mut row, &mut count).is_err() || count == 0 {
                            break;
                        }
                        let Some(obj) = row[0].as_ref() else { break };
                        let mut name = VARIANT::default();
                        let mut val = VARIANT::default();
                        if obj.Get(w!("Identifier"), 0, &mut name, None, None).is_err()
                            || obj.Get(w!("Value"), 0, &mut val, None, None).is_err()
                        {
                            continue;
                        }
                        if let (Ok(id), Ok(v)) = (BSTR::try_from(&name), f64::try_from(&val)) {
                            if !(1.0..=130.).contains(&v) {
                                continue;
                            }
                            let id = id.to_string().to_ascii_lowercase();
                            let temp = v.round() as i16;
                            if id.contains("cpu/") {
                                cpu = Some(temp.max(cpu.unwrap_or(0)));
                            }
                            if id.contains("/gpu-") {
                                gpu = Some(temp.max(gpu.unwrap_or(0)));
                            }
                        }
                    }
                }
            }
            CoUninitialize();
        }
    }
    (cpu, gpu.or_else(nvidia_temp))
}

fn nvidia_temp() -> Option<i16> {
    use windows_sys::Win32::{Foundation::FreeLibrary, System::LibraryLoader::*};
    type Device = *mut std::ffi::c_void;
    type Init = unsafe extern "C" fn() -> i32;
    type Handle = unsafe extern "C" fn(u32, *mut Device) -> i32;
    type Temperature = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
    // Use only the driver's system copy. No vendor library ships with Pillfer.
    unsafe {
        let dll = LoadLibraryExW(
            windows_sys::w!("nvml.dll"),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return None;
        }
        let value = (|| {
            let init = std::mem::transmute::<_, Init>(GetProcAddress(
                dll,
                c"nvmlInit_v2".as_ptr().cast(),
            )?);
            let shutdown = std::mem::transmute::<_, Init>(GetProcAddress(
                dll,
                c"nvmlShutdown".as_ptr().cast(),
            )?);
            let handle = std::mem::transmute::<_, Handle>(GetProcAddress(
                dll,
                c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast(),
            )?);
            let read = std::mem::transmute::<_, Temperature>(GetProcAddress(
                dll,
                c"nvmlDeviceGetTemperature".as_ptr().cast(),
            )?);
            if init() != 0 {
                return None;
            }
            let mut dev = null_mut();
            let mut temp = 0;
            let ok = handle(0, &mut dev) == 0 && !dev.is_null() && read(dev, 0, &mut temp) == 0;
            shutdown();
            (ok && (1..=130).contains(&temp)).then_some(temp as i16)
        })();
        FreeLibrary(dll);
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counter_changes_exclude_idle_and_new_adapters() {
        let a = Counters {
            time: Instant::now(),
            cpu: Some((20, 100)),
            net: HashMap::from([(1, (0, 0)), (2, (99, 99))]),
        };
        let b = Counters {
            time: a.time + Duration::from_secs(2),
            cpu: Some((95, 200)),
            net: HashMap::from([(1, (4_000_000, 2_000_000)), (2, (1, 1)), (3, (999, 888))]),
        };
        let mut s = Stats::default();
        b.delta(&a, &mut s);
        assert_eq!(s.cpu, Some(25.));
        assert_eq!(s.network, Some((2., 1.)));
    }
    #[test]
    #[ignore = "reads local hardware counters"]
    fn live_hardware() {
        let quick = Monitor::quick();
        let _ = quick.rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let sample = quick.rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sample.cpu.is_some() && sample.memory.is_some());
        assert!(sample.drives.is_empty() && sample.network.is_none() && sample.cpu_temp.is_none() && sample.gpu_temp.is_none());
        eprintln!("Quick CPU {:?}, GPU {:?}, RAM {:?}",sample.cpu,sample.gpu,sample.memory);
        let closed = quick.rx.clone();
        drop(quick);
        assert!(matches!(closed.recv_timeout(Duration::from_secs(3)),Err(crossbeam_channel::RecvTimeoutError::Disconnected)));
        let monitor = Monitor::open();
        let _ = monitor.rx.recv_timeout(Duration::from_secs(12)).unwrap();
        let stats = monitor.rx.recv_timeout(Duration::from_secs(5)).unwrap();
        eprintln!("{stats:?}");
        assert!(stats.cpu.is_some() && stats.memory.is_some() && !stats.drives.is_empty());
        let rx = monitor.rx.clone();
        drop(monitor);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(3)),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected)
        ));
    }
}
