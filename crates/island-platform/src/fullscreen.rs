use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GWL_STYLE, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect,
    HWND_TOPMOST, IsIconic, IsWindowVisible, IsZoomed, RealGetWindowClassW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_CAPTION, WS_POPUP,
};

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "XamlExplorerHostIslandWindow",
    "CoreWindow",
    "ForegroundStaging",
    "#32771",
];

const TOPMOST_IGNORE_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Xaml_WindowedPopupClass",
    "CoreWindow",
    "ForegroundStaging",
    "#32768",
    "tooltips_class32",
];

fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { RealGetWindowClassW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}

pub fn is_foreground_fullscreen(island_hwnd: HWND) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() || fg == island_hwnd {
        return false;
    }
    if !unsafe { IsWindowVisible(fg) }.as_bool() || unsafe { IsIconic(fg) }.as_bool() {
        return false;
    }

    if unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) }
        != unsafe { MonitorFromWindow(island_hwnd, MONITOR_DEFAULTTONEAREST) }
    {
        return false;
    }
    if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN {
            return true;
        }
    }

    let mut cloaked: u32 = 0;
    let _ = unsafe {
        DwmGetWindowAttribute(
            fg,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if cloaked != 0 {
        return false;
    }

    let cls = window_class_name(fg);
    if SHELL_CLASSES.iter().any(|&c| cls.eq_ignore_ascii_case(c)) {
        return false;
    }

    let style = unsafe { GetWindowLongW(fg, GWL_STYLE) } as u32;
    if unsafe { IsZoomed(fg) }.as_bool() && (style & WS_CAPTION.0) != 0 {
        return false;
    }

    let mut rect = RECT::default();
    if unsafe { GetWindowRect(fg, &mut rect) }.is_err() {
        return false;
    }

    let mon = unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        return false;
    }

    let covers_monitor = rect.left <= mi.rcMonitor.left
        && rect.top <= mi.rcMonitor.top
        && rect.right >= mi.rcMonitor.right
        && rect.bottom >= mi.rcMonitor.bottom;

    let borderless_or_popup = (style & WS_POPUP.0) != 0 || (style & WS_CAPTION.0) == 0;
    covers_monitor && borderless_or_popup
}

pub fn ensure_topmost(island_hwnd: HWND) {
    let mut island_rect = RECT::default();
    if unsafe { GetWindowRect(island_hwnd, &mut island_rect) }.is_err() {
        return;
    }

    let mut covered = false;
    let mut cur = unsafe { GetWindow(island_hwnd, GW_HWNDPREV) }.ok();
    let mut steps = 0;
    while let Some(w) = cur {
        if w.0.is_null() || steps > 40 {
            break;
        }
        steps += 1;
        if unsafe { IsWindowVisible(w) }.as_bool() {
            let cls = window_class_name(w);
            if !TOPMOST_IGNORE_CLASSES
                .iter()
                .any(|&c| cls.eq_ignore_ascii_case(c))
            {
                let mut r = RECT::default();
                if unsafe { GetWindowRect(w, &mut r) }.is_ok() {
                    let ix = (r.right.min(island_rect.right) - r.left.max(island_rect.left)).max(0);
                    let iy = (r.bottom.min(island_rect.bottom) - r.top.max(island_rect.top)).max(0);
                    if ix * iy >= 256 {
                        covered = true;
                        break;
                    }
                }
            }
        }
        cur = unsafe { GetWindow(w, GW_HWNDPREV) }.ok();
    }

    if covered {
        unsafe {
            let _ = SetWindowPos(
                island_hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

fn toggle_topmost(hwnd: HWND) -> windows::core::Result<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, HWND_NOTOPMOST, WS_EX_TOPMOST};
    let pinned = || unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
    let enable = !pinned();
    unsafe {
        SetWindowPos(
            hwnd,
            Some(if enable { HWND_TOPMOST } else { HWND_NOTOPMOST }),
            0,
            0,
            0,
            0,
            SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOACTIVATE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOOWNERZORDER,
        )?;
    }

    if pinned() != enable {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    Ok(enable)
}

pub fn toggle_foreground_pin(island: HWND) -> Option<(bool, String)> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() || hwnd == island || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return None;
    }
    let class = window_class_name(hwnd);
    if SHELL_CLASSES.contains(&class.as_str()) || TOPMOST_IGNORE_CLASSES.contains(&class.as_str()) {
        return None;
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let name = island_providers::audio::process_name(pid).unwrap_or(class);
    if unsafe { GetForegroundWindow() } != hwnd {
        return None;
    }
    Some((toggle_topmost(hwnd).ok()?, name))
}

#[cfg(test)]
#[test]
fn pins_and_unpins_private_test_window() {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;
    unsafe {
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            None,
            WS_OVERLAPPEDWINDOW,
            -30000,
            -30000,
            32,
            32,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        // STARTUPINFO may force the first ShowWindow to hide the test process.
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        assert!(IsWindowVisible(hwnd).as_bool());
        assert!(toggle_topmost(hwnd).unwrap());
        assert!(!toggle_topmost(hwnd).unwrap());
        DestroyWindow(hwnd).unwrap();
    }
}
