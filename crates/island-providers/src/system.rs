use anyhow::Result;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use island_core::ProviderActivity;
use island_core::{BatteryState, BtDeviceBattery, IslandEvent, PrivacyState};
use std::collections::HashSet;
use std::time::Duration;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING, DEVPROPTYPE};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_core::GUID;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

// Windows execution state belongs to the calling thread. Keep this guard
// on the overlay thread for both activation and cleanup.
#[derive(Default)]
pub struct Caffeine {
    minutes: Option<u16>,
    deadline: Option<std::time::Instant>,
    thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Caffeine {
    pub fn minutes(&self) -> Option<u16> { self.minutes }

    pub fn remaining_seconds(&self, now: std::time::Instant) -> Option<u32> {
        let remaining = self.deadline?.saturating_duration_since(now);
        Some(remaining.as_secs() as u32 + u32::from(remaining.subsec_nanos() != 0))
    }

    pub fn expired(&self, now: std::time::Instant) -> bool {
        self.deadline.is_some_and(|end| now >= end)
    }

    // None = off, Some(0) = until manually disabled or the process exits.
    pub fn set(&mut self, minutes: Option<u16>) -> bool {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
        let flags = if minutes.is_some() {
            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
        } else { ES_CONTINUOUS };
        let ok = unsafe { SetThreadExecutionState(flags) }.0 != 0;
        if ok {
            self.minutes = minutes;
            self.deadline = minutes.filter(|m| *m > 0)
                .map(|m| std::time::Instant::now() + Duration::from_secs(u64::from(m) * 60));
        } else if self.expired(std::time::Instant::now()) {
            self.deadline = Some(std::time::Instant::now() + Duration::from_secs(30));
        }
        ok
    }
}

impl Drop for Caffeine {
    fn drop(&mut self) {
        if self.minutes.is_some() { self.set(None); }
    }
}

#[cfg(test)]
#[test]
fn caffeine_windows_timer_and_reset() {
    // Separate thread so even a failed assertion releases the power request.
    std::thread::spawn(|| {
        let mut guard = Caffeine::default();
        for minutes in [30, 60, 120] {
            assert!(guard.set(Some(minutes)));
            let end = guard.deadline.unwrap();
            assert_eq!(guard.remaining_seconds(end - Duration::from_secs(u64::from(minutes) * 60)),
                Some(u32::from(minutes) * 60));
            assert_eq!(guard.remaining_seconds(end - Duration::from_millis(1)), Some(1));
            assert_eq!(guard.remaining_seconds(end), Some(0));
            assert!(!guard.expired(end - Duration::from_secs(1)));
            assert!(guard.expired(end));
            assert!((end - std::time::Instant::now()).as_secs().abs_diff(u64::from(minutes) * 60) <= 1);
        }
        assert!(guard.set(Some(0)));
        assert!(guard.deadline.is_none());
        assert_eq!(guard.remaining_seconds(std::time::Instant::now()), None);
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
        let flags = ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED;
        // Reapply the same state and inspect the previous flags returned by Windows.
        let active = unsafe { SetThreadExecutionState(flags) };
        assert_eq!(active.0 & flags.0, flags.0);
        assert!(guard.set(None));
        assert!(guard.minutes().is_none());
        let cleared = unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        assert_eq!(cleared.0 & flags.0, ES_CONTINUOUS.0);
    }).join().unwrap();
}

const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

const DEVPKEY_DEVICE_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 14,
};

const DEVPKEY_DEVICE_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC),
    pid: 10,
};

pub fn spawn_system_watcher(event_tx: Sender<IslandEvent>, activity: Receiver<ProviderActivity>) {
    std::thread::Builder::new()
        .name("pillfer-system".into())
        .spawn(move || {
            let mut last_mic = false;
            let mut last_cam = false;
            let mut last_pct = 255u8;
            let mut last_chg = false;
            let mut last_ac = false;
            let mut last_bt_sig = String::new();
            let mut cached_bt = Vec::new();
            let mut delay = 1200;
            let mut tick = 0u64;

            loop {
                let priv_state = read_privacy_state();
                if priv_state.mic_active != last_mic || priv_state.cam_active != last_cam {
                    last_mic = priv_state.mic_active;
                    last_cam = priv_state.cam_active;
                    let _ = event_tx.send(IslandEvent::PrivacyUpdated(priv_state));
                }

                if tick % 20 == 0 {
                    cached_bt = read_bluetooth_batteries();
                }

                if tick % 4 == 0 {
                    let mut bat = read_battery_state();
                    bat.bluetooth = cached_bt.clone();
                    let bt_sig = format!(
                        "{:?}",
                        bat.bluetooth
                            .iter()
                            .map(|b| (b.container, &b.name, b.percent))
                            .collect::<Vec<_>>()
                    );
                    if bat.percent != last_pct
                        || bat.charging != last_chg
                        || bat.on_ac != last_ac
                        || bt_sig != last_bt_sig
                    {
                        last_pct = bat.percent;
                        last_chg = bat.charging;
                        last_ac = bat.on_ac;
                        last_bt_sig = bt_sig;
                        let _ = event_tx.send(IslandEvent::BatteryUpdated(bat));
                    }
                }

                tick = tick.wrapping_add(1);
                let started = std::time::Instant::now();
                loop {
                    let wait = Duration::from_millis(delay).saturating_sub(started.elapsed());
                    match activity.recv_timeout(wait) {
                        Ok(ProviderActivity::Parked) => delay = 2500,
                        Ok(ProviderActivity::Idle) => delay = 1200,
                        Ok(_) if delay == 650 => continue,
                        Ok(_) => {
                            delay = 650;
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        })
        .ok();
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn startup_registered() -> Result<bool> {
    Ok(startup_command(RUN_KEY)?.is_some_and(|value| !value.trim().is_empty()))
}

fn startup_command(path: &str) -> Result<Option<String>> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match hkcu.open_subkey(path).and_then(|key| key.get_value("Pillfer")) {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub fn set_run_at_startup(enabled: bool) -> Result<()> {
    write_startup(RUN_KEY, enabled)
}

fn write_startup(path: &str, enabled: bool) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let expected = if enabled {
        let (run, _) = hkcu.create_subkey(path)?;
        let command = format!(r#""{}""#, std::env::current_exe()?.display());
        run.set_value("Pillfer", &command)?;
        Some(command)
    } else {
        let result = hkcu.open_subkey_with_flags(path, KEY_SET_VALUE)
            .and_then(|key| key.delete_value("Pillfer"));
        if let Err(err) = result {
            if err.kind() != std::io::ErrorKind::NotFound {
                return Err(err.into());
            }
        }
        None
    };
    anyhow::ensure!(startup_command(path)? == expected, "Startup registration verification failed");
    Ok(())
}

#[test]
#[ignore = "uses a temporary registry key outside Windows startup"]
fn startup_round_trip_in_isolated_key() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let suffix = dir.path().file_name().unwrap().to_string_lossy();
    let path = format!(r"Software\PillferTest-{suffix}");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    anyhow::ensure!(hkcu.open_subkey(&path).is_err());
    write_startup(&path, false)?;
    write_startup(&path, true)?;
    let expected = format!(r#""{}""#, std::env::current_exe()?.display());
    assert_eq!(startup_command(&path)?, Some(expected));
    write_startup(&path, false)?;
    assert_eq!(startup_command(&path)?, None);
    hkcu.delete_subkey(&path)?;
    Ok(())
}

fn read_bluetooth_batteries() -> Vec<BtDeviceBattery> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    unsafe {
        let Ok(hdev) = SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else {
            return out;
        };
        if hdev.is_invalid() {
            return out;
        }
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        let mut idx = 0u32;
        while SetupDiEnumDeviceInfo(hdev, idx, &mut dev_data).is_ok() {
            idx += 1;
            let mut prop_type = DEVPROPTYPE::default();
            let mut bat_buf = [0u8; 4];
            let mut req_size = 0u32;
            let ok = SetupDiGetDevicePropertyW(
                hdev,
                &dev_data,
                &DEVPKEY_BLUETOOTH_BATTERY,
                &mut prop_type,
                Some(&mut bat_buf),
                Some(&mut req_size),
                0,
            )
            .is_ok();
            if !ok || prop_type != DEVPROP_TYPE_BYTE || req_size < 1 {
                continue;
            }
            let pct = bat_buf[0];
            if pct > 100 {
                continue;
            }
            let name = read_dev_string_prop(hdev, &dev_data, &DEVPKEY_DEVICE_FRIENDLY_NAME)
                .or_else(|| read_dev_string_prop(hdev, &dev_data, &DEVPKEY_DEVICE_NAME))
                .unwrap_or_else(|| "Bluetooth".to_string());
            let clean = name.trim().to_string();
            let key = windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId;
            let property = DEVPROPKEY { fmtid: key.fmtid, pid: key.pid };
            let mut bytes = [0u8; 16];
            let container = if SetupDiGetDevicePropertyW(hdev, &dev_data, &property,
                &mut prop_type, Some(&mut bytes), Some(&mut req_size), 0).is_ok()
                && prop_type == DEVPROP_TYPE_GUID && req_size == 16 {
                Some(std::ptr::read_unaligned(bytes.as_ptr().cast::<GUID>()).to_u128())
                    .filter(|id| *id != 0)
            } else { None };
            if !clean.is_empty() && seen.insert((container, clean.clone())) {
                out.push(BtDeviceBattery {
                    container,
                    name: clean,
                    percent: pct,
                });

            }
        }
        let _ = SetupDiDestroyDeviceInfoList(hdev);
    }
    out
}

unsafe fn read_dev_string_prop(
    hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut buf = [0u8; 256];
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            hdev,
            dev_data,
            key,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut req),
            0,
        )
    }
    .is_ok();
    if !ok || prop_type != DEVPROP_TYPE_STRING || req < 2 {
        return None;
    }
    let byte_len = (req as usize).min(buf.len());
    let u16_len = byte_len / 2;
    let mut units = Vec::with_capacity(u16_len);
    for chunk in buf[..u16_len * 2].chunks_exact(2) {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    let s = String::from_utf16_lossy(&units);
    if s.is_empty() { None } else { Some(s) }
}

pub(crate) fn app_name(process: String) -> String {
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
        "ms-teams" | "msteams" | "microsoftteams" | "teams" => "Microsoft Teams",
        "wmplayer" => "Media Player",
        "applemusic" => "Apple Music",
        _ => return process,
    }.into()
}

#[test]
fn privacy_and_mixer_use_exact_app_names() {
    assert_eq!(app_name("msedge".into()), "Microsoft Edge");
    assert_eq!(app_name("CHROME.EXE".into()), "Google Chrome");
    assert_eq!(app_name("MSTeams".into()), "Microsoft Teams");
    assert_eq!(app_name("MyEdgePlayer".into()), "MyEdgePlayer");
}

fn read_privacy_state() -> PrivacyState {
    let mic = find_active_consent_app("microphone");
    let cam = find_active_consent_app("webcam");
    PrivacyState {
        mic_active: mic.is_some(),
        cam_active: cam.is_some(),
        mic_app: mic,
        cam_app: cam,
    }
}

fn find_active_consent_app(kind: &str) -> Option<String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let base = format!(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{kind}"
    );
    let root = hkcu.open_subkey(&base).ok()?;

    for name in root.enum_keys().flatten() {
        if name.eq_ignore_ascii_case("NonPackaged") {
            if let Ok(np) = root.open_subkey(&name) {
                for app_key in np.enum_keys().flatten() {
                    if let Ok(sub) = np.open_subkey(&app_key) {
                        if is_consent_active(&sub) {
                            let clean = app_key.rsplit('#').next().unwrap_or(&app_key);
                            return Some(app_name(clean.strip_suffix(".exe").unwrap_or(clean).to_string()));
                        }
                    }
                }
            }
        } else if let Ok(sub) = root.open_subkey(&name) {
            if is_consent_active(&sub) {
                let clean = name.split('_').next().unwrap_or(&name);
                return Some(app_name(clean.to_string()));
            }
        }
    }
    None
}

fn is_consent_active(key: &RegKey) -> bool {
    let start: u64 = key.get_value("LastUsedTimeStart").unwrap_or(0);
    let stop: u64 = key.get_value("LastUsedTimeStop").unwrap_or(1);
    start != 0 && stop == 0
}

fn read_battery_state() -> BatteryState {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_err() {
        return BatteryState::default();
    }
    let has_battery = sps.BatteryFlag != 128 && sps.BatteryFlag != 255 && sps.BatteryLifePercent <= 100;
    BatteryState {
        has_battery,
        percent: if sps.BatteryLifePercent <= 100 {
            sps.BatteryLifePercent
        } else {
            100
        },
        charging: (sps.BatteryFlag & 8) != 0,
        on_ac: sps.ACLineStatus == 1,
        bluetooth: Vec::new(),
    }
}
