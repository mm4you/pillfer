use anyhow::Result;
use crossbeam_channel::Sender;
use island_core::{BatteryState, BtDeviceBattery, IslandEvent, PrivacyState};
use std::collections::HashSet;
use std::time::Duration;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROPTYPE};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_core::GUID;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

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

pub fn spawn_system_watcher(event_tx: Sender<IslandEvent>) {
    std::thread::Builder::new()
        .name("pillfer-system".into())
        .spawn(move || {
            let mut last_mic = false;
            let mut last_cam = false;
            let mut last_pct = 255u8;
            let mut last_chg = false;
            let mut last_ac = false;
            let mut last_bt_sig = String::new();
            let mut cached_bt: Vec<BtDeviceBattery> = read_bluetooth_batteries();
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
                            .map(|b| (&b.name, b.percent))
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
                std::thread::sleep(Duration::from_millis(650));
            }
        })
        .ok();
}

pub fn set_run_at_startup(enabled: bool) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let run = hkcu.open_subkey_with_flags(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        KEY_SET_VALUE,
    )?;
    if enabled {
        let exe = std::env::current_exe()?;
        let val = format!("\"{}\"", exe.display());
        run.set_value("Pillfer", &val)?;
    } else {
        let _ = run.delete_value("Pillfer");
    }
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
            if !clean.is_empty() && seen.insert(clean.clone()) {
                out.push(BtDeviceBattery {
                    name: clean,
                    percent: pct,
                });
                if out.len() >= 4 {
                    break;
                }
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
                            return Some(clean.strip_suffix(".exe").unwrap_or(clean).to_string());
                        }
                    }
                }
            }
        } else if let Ok(sub) = root.open_subkey(&name) {
            if is_consent_active(&sub) {
                let clean = name.split('_').next().unwrap_or(&name);
                return Some(clean.to_string());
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
