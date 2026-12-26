use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow,
    },
};

#[derive(Default)]
pub(crate) struct ReturnFocus(Option<(HWND, u32)>);

impl ReturnFocus {
    pub fn activate(&mut self, overlay: HWND) {
        self.remember(overlay);
        unsafe {
            let _ = SetForegroundWindow(overlay);
        }
    }

    pub fn remember(&mut self, overlay: HWND) {
        let current = unsafe { GetForegroundWindow() };
        if current == overlay {
            return;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(current, Some(&mut pid)) };
        self.0 = (pid != 0 && pid != std::process::id()).then_some((current, pid));
    }

    pub fn finish(&mut self, overlay: HWND) {
        let Some((target, saved_pid)) = self.0.take() else {
            return;
        };
        // Never take focus back from an app the user switched to, or from
        // a program opened by a palette command.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(target, Some(&mut pid));
            if pid == saved_pid
                && GetForegroundWindow() == overlay
                && IsWindowVisible(target).as_bool()
                && !IsIconic(target).as_bool()
            {
                let _ = SetForegroundWindow(target);
            }
        }
    }
}
