use crossbeam_channel::Sender;
use island_core::{BatteryState, IslandEvent, PrivacyState};
use std::time::Duration;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

pub fn spawn_system_watcher(event_tx: Sender<IslandEvent>) {
    std::thread::Builder::new()
        .name("aether-system".into())
        .spawn(move || {
            let mut last_mic = false;
            let mut last_cam = false;
            let mut last_pct = 255u8;
            let mut last_chg = false;
            let mut last_ac = false;
            let mut tick = 0u64;

            loop {
                let priv_state = read_privacy_state();
                if priv_state.mic_active != last_mic || priv_state.cam_active != last_cam {
                    last_mic = priv_state.mic_active;
                    last_cam = priv_state.cam_active;
                    let _ = event_tx.send(IslandEvent::PrivacyUpdated(priv_state));
                }

                if tick % 4 == 0 {
                    let bat = read_battery_state();
                    if bat.percent != last_pct || bat.charging != last_chg || bat.on_ac != last_ac {
                        last_pct = bat.percent;
                        last_chg = bat.charging;
                        last_ac = bat.on_ac;
                        let _ = event_tx.send(IslandEvent::BatteryUpdated(bat));
                    }
                }

                tick = tick.wrapping_add(1);
                std::thread::sleep(Duration::from_millis(650));
            }
        })
        .ok();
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
