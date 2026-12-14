use island_core::audio_output::{AudioOutput, OutputKind};
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_ContainerId, PKEY_Device_EnumeratorName, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, PROPERTYKEY};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, DigitalAudioDisplayDevice, ERole, Headphones, Headset, IMMDevice,
    IMMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, Speakers, eCommunications, eConsole,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PropVariantClear, PropVariantToGUID, PropVariantToStringAlloc, PropVariantToUInt32,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows_core::{GUID, HRESULT, HSTRING, IUnknown_Vtbl, Interface, PCWSTR, PWSTR, Result};

pub(super) fn take_string(value: PWSTR) -> Result<String> {
    unsafe {
        let text = value
            .to_string()
            .map_err(|_| windows_core::Error::from(E_FAIL));
        CoTaskMemFree(Some(value.0.cast()));
        text
    }
}

fn read_property<T>(
    store: &IPropertyStore,
    key: &PROPERTYKEY,
    read: impl FnOnce(&PROPVARIANT) -> Result<T>,
) -> Option<T> {
    let mut prop = unsafe { store.GetValue(key) }.ok()?;
    let result = read(&prop);
    unsafe {
        let _ = PropVariantClear(&mut prop);
    }
    result.ok()
}

fn default_id(devices: &IMMDeviceEnumerator, role: ERole) -> Result<String> {
    take_string(unsafe { devices.GetDefaultAudioEndpoint(eRender, role)?.GetId()? })
}

fn describe(device: &IMMDevice, default: Option<&str>) -> Result<AudioOutput> {
    let id = take_string(unsafe { device.GetId()? })?;
    let store = unsafe { device.OpenPropertyStore(STGM_READ)? };
    let string = |v: &PROPVARIANT| take_string(unsafe { PropVariantToStringAlloc(v)? });
    let name = read_property(&store, &PKEY_Device_FriendlyName, string)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| id.clone());
    let bus = read_property(&store, &PKEY_Device_EnumeratorName, string).unwrap_or_default();
    let form = read_property(&store, &PKEY_AudioEndpoint_FormFactor, |v| unsafe {
        PropVariantToUInt32(v)
    });
    let container = read_property(&store, &PKEY_Device_ContainerId, |v| unsafe {
        PropVariantToGUID(v)
    })
    .map(|guid| guid.to_u128())
    .filter(|id| *id != 0);
    let label = name.to_lowercase();
    let kind = if bus.to_uppercase().starts_with("BTH") || label.contains("bluetooth") {
        OutputKind::Bluetooth
    } else if form == Some(DigitalAudioDisplayDevice.0 as u32) || label.contains("hdmi") {
        OutputKind::Display
    } else if form == Some(Headphones.0 as u32) || form == Some(Headset.0 as u32) {
        OutputKind::Headphones
    } else if form == Some(Speakers.0 as u32) {
        OutputKind::Speakers
    } else {
        OutputKind::Other
    };
    Ok(AudioOutput {
        is_default: Some(id.as_str()) == default,
        id,
        name,
        container,
        kind,
    })
}

pub fn enumerate(devices: &IMMDeviceEnumerator) -> Result<Vec<AudioOutput>> {
    let default = default_id(devices, eConsole).ok();
    let list = unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)? };
    let mut result = Vec::new();
    for i in 0..unsafe { list.GetCount()? } {
        if let Ok(item) = unsafe { list.Item(i) }.and_then(|dev| describe(&dev, default.as_deref()))
        {
            result.push(item);
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(result)
}

// Undocumented IPolicyConfig ABI. This IID has ten methods between IUnknown and
// SetDefaultEndpoint. See https://docs.lizardbyte.dev/projects/sunshine/v2025.628.4510/PolicyConfig_8h_source.html
windows_core::imp::define_interface!(
    IPolicyConfig,
    PolicyVtable,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
#[repr(C)]
pub struct PolicyVtable {
    base: IUnknown_Vtbl,
    unused: [usize; 10],
    set_default: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
}

fn policy() -> Result<IPolicyConfig> {
    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    unsafe { CoCreateInstance(&CLASS, None, CLSCTX_INPROC_SERVER) }
}

const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

fn apply_roles(
    target: &str,
    current: impl Fn(ERole) -> Result<String>,
    set: impl Fn(ERole, &str) -> Result<()>,
) -> Result<()> {
    let previous = ROLES.map(&current);
    let mut changed: Vec<usize> = Vec::new();
    for (index, role) in ROLES.iter().copied().enumerate() {
        if previous[index].as_deref().ok() == Some(target) {
            continue;
        }
        if let Err(error) = set(role, target) {
            for i in changed.into_iter().rev() {
                if let Ok(old) = &previous[i] {
                    let _ = set(ROLES[i], old);
                }
            }
            return Err(error);
        }
        changed.push(index);
    }
    if ROLES
        .iter()
        .any(|&role| current(role).as_deref().ok() != Some(target))
    {
        for i in changed.into_iter().rev() {
            if let Ok(old) = &previous[i] {
                let _ = set(ROLES[i], old);
            }
        }
        return Err(E_FAIL.into());
    }
    Ok(())
}

pub fn switch(devices: &IMMDeviceEnumerator, id: &str) -> Result<String> {
    let endpoint = enumerate(devices)?
        .into_iter()
        .find(|item| item.id == id)
        .ok_or_else(|| windows_core::Error::from(E_INVALIDARG))?;
    let client = policy()?;
    apply_roles(
        id,
        |role| default_id(devices, role),
        |role, target| {
            let wide = HSTRING::from(target);
            unsafe {
                (client.vtable().set_default)(client.as_raw(), PCWSTR(wide.as_ptr()), role).ok()
            }
        },
    )?;
    Ok(endpoint.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn failed_switch_restores_previous_roles() {
        let values = RefCell::new(["a".to_string(), "b".to_string(), "c".to_string()]);
        let current = |role: ERole| Ok(values.borrow()[role.0 as usize].clone());
        let write = |role: ERole, id: &str| {
            if role == eCommunications {
                return Err(E_FAIL.into());
            }
            values.borrow_mut()[role.0 as usize] = id.to_owned();
            Ok(())
        };
        assert!(apply_roles("target", current, write).is_err());
        assert_eq!(*values.borrow(), ["a", "b", "c"]);
        apply_roles("target", current, |role, id| {
            values.borrow_mut()[role.0 as usize] = id.to_owned();
            Ok(())
        })
        .unwrap();
        assert_eq!(*values.borrow(), ["target"; 3]);
    }

    #[test]
    #[ignore = "requires a Windows audio service and at least one active output"]
    fn real_endpoint_inventory_and_policy_activation_without_switching() -> Result<()> {
        use windows::Win32::Media::Audio::MMDeviceEnumerator;
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        let result = (|| {
            let devices =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)? };
            let list = enumerate(&devices)?;
            println!("{} active outputs", list.len());
            assert_eq!(list.iter().filter(|d| d.is_default).count(), 1);
            assert!(list.iter().all(|d| !d.id.is_empty() && !d.name.is_empty()));
            let _client = policy()?;
            Ok(())
        })();
        unsafe {
            CoUninitialize();
        }
        result
    }
}
