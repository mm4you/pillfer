use island_core::Config;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{LPARAM, POINT, RECT},
    Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
        MONITORINFOEXW, MonitorFromPoint,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::GetCursorPos,
    },
};
use windows::core::BOOL;

pub struct Display {
    pub name: String,
    pub rect: RECT,
    pub primary: bool,
    handle: HMONITOR,
}

impl Display {
    pub fn brightness_target(&self, only_display: bool) -> island_core::bus::BrightnessDisplay {
        island_core::bus::BrightnessDisplay {
            handle: self.handle.0 as isize,
            name: self.name.clone(),
            only_display,
        }
    }

    pub fn scale(&self) -> f32 {
        let (mut x, mut y) = (96, 96);
        if unsafe { GetDpiForMonitor(self.handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok()
            && x >= 72
        {
            x as f32 / 96.0
        } else {
            1.0
        }
    }

    pub fn origin(&self, width: f32, scale: f32) -> (i32, i32) {
        let r = self.rect;
        (
            r.left + (r.right - r.left - (width * scale).round() as i32) / 2,
            r.top,
        )
    }
}

unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> BOOL {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) }.as_bool() {
        let end = info
            .szDevice
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(info.szDevice.len());
        let list = unsafe { &mut *(param.0 as *mut Vec<Display>) };
        list.push(Display {
            name: String::from_utf16_lossy(&info.szDevice[..end]),
            rect: info.monitorInfo.rcMonitor,
            primary: info.monitorInfo.dwFlags & 1 != 0,
            handle,
        });
    }
    true.into()
}

pub fn enumerate() -> anyhow::Result<Vec<Display>> {
    let mut list: Vec<Display> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut list) as isize),
        )
    }
    .ok()?;
    anyhow::ensure!(!list.is_empty(), "No active display");
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

pub fn fixed(list: &[Display], cfg: &Config) -> usize {
    list.iter()
        .position(|d| d.name == cfg.preferred_monitor)
        .or_else(|| list.iter().position(|d| d.primary))
        .unwrap_or(0)
}

pub fn cursor(list: &[Display]) -> Option<usize> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    let handle = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    list.iter().position(|d| d.handle == handle)
}

pub fn initial(list: &[Display], cfg: &Config) -> usize {
    if cfg.follow_mouse_monitor {
        if let Some(i) = cursor(list) {
            return i;
        }
    }
    fixed(list, cfg)
}

#[derive(Default)]
pub struct Follow {
    pending: Option<(usize, Instant)>,
}
impl Follow {
    pub fn poll(&mut self, current: usize, target: Option<usize>, now: Instant) -> Option<usize> {
        let Some(target) = target.filter(|t| *t != current) else {
            self.pending = None;
            return None;
        };
        match self.pending {
            Some((i, t)) if i == target => {
                if now.duration_since(t) >= Duration::from_millis(200) {
                    self.pending = None;
                    return Some(i);
                }
            }
            _ => self.pending = Some((target, now)),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_jitter_and_third_display_restart_delay() {
        let mut f = Follow::default();
        let t = Instant::now();
        for (ms, i) in [(0, 1), (180, 0), (190, 1), (250, 2), (449, 2)] {
            assert_eq!(f.poll(0, Some(i), t + Duration::from_millis(ms)), None);
        }
        assert_eq!(f.poll(0, Some(2), t + Duration::from_millis(450)), Some(2));
    }
    #[test]
    fn negative_origin_and_disconnected_preference() {
        let other = Display {
            name: "second".into(),
            rect: RECT {
                left: -1920,
                top: -200,
                right: 0,
                bottom: 880,
            },
            primary: false,
            handle: HMONITOR::default(),
        };
        assert_eq!(other.origin(760.0, 1.5), (-1530, -200));
        let primary = Display {
            name: "first".into(),
            rect: RECT::default(),
            primary: true,
            handle: HMONITOR::default(),
        };
        let list = [other, primary];
        let cfg = Config {
            preferred_monitor: "second".into(),
            ..Default::default()
        };
        assert_eq!(fixed(&list, &cfg), 0);
        assert_eq!(fixed(&list[1..], &cfg), 0);
        assert_eq!(fixed(&list, &Config::default()), 1);
    }
    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn live_monitors() {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
        };
        let old =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let list = enumerate().unwrap();
        assert!(list.iter().any(|d| d.primary));
        assert!(cursor(&list).is_some());
        for d in list {
            assert!(!d.name.is_empty());
            eprintln!("{} {:?} scale {}", d.name, d.rect, d.scale());
        }
        unsafe {
            SetThreadDpiAwarenessContext(old);
        }
    }
}
