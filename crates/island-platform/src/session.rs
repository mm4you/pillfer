use windows::Win32::{
    Foundation::HWND,
    System::RemoteDesktop::{
        NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
    },
    UI::WindowsAndMessaging::*,
};

pub struct Registration(HWND);

impl Registration {
    pub fn new(hwnd: HWND) -> Option<Self> {
        match unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } {
            Ok(()) => Some(Self(hwnd)),
            Err(error) => {
                tracing::warn!("Session notifications unavailable: {error}");
                None
            }
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.0);
        }
    }
}

#[derive(Default)]
pub struct Session {
    locked: bool,
    disconnected: bool,
    suspended: bool,
    interrupted: bool,
    refresh: bool,
}

impl Session {
    pub fn inactive(&self) -> bool {
        self.locked || self.disconnected || self.suspended
    }

    pub fn notify(&mut self, msg: u32, event: u32) {
        match (msg, event) {
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => self.locked = true,
            (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => self.locked = false,
            (WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => {
                self.disconnected = true
            }
            (WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT) => {
                self.disconnected = false
            }
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => self.suspended = true,
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
                self.suspended = false
            }
            _ => return,
        }
        // A lock and unlock can arrive during the same message pump iteration.
        self.interrupted |= self.inactive();
        self.refresh = true;
    }

    pub fn take_interruption(&mut self) -> bool {
        std::mem::take(&mut self.interrupted)
    }

    pub fn take_refresh(&mut self) -> bool {
        !self.inactive() && std::mem::take(&mut self.refresh)
    }

    pub fn park(&self, fullscreen: bool, volume: bool) -> bool {
        self.inactive() || (fullscreen && !volume)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_and_volume_cannot_override_a_locked_or_disconnected_session() {
        let mut session = Session::default();
        assert!(!session.park(true, true));
        session.notify(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
        session.notify(WM_POWERBROADCAST, PBT_APMSUSPEND);
        session.notify(WM_WTSSESSION_CHANGE, WTS_REMOTE_DISCONNECT);
        session.notify(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC);
        assert!(session.park(false, true));
        assert!(!session.take_refresh());
        session.notify(WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT);
        assert!(session.park(true, true));
        session.notify(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK);
        assert!(session.take_refresh());
        assert!(!session.take_refresh());
        assert!(!session.park(false, false));
        assert!(session.park(true, false));
    }

    #[test]
    fn short_suspend_still_closes_sensitive_views_once() {
        let mut session = Session::default();
        session.notify(WM_POWERBROADCAST, PBT_APMSUSPEND);
        session.notify(WM_POWERBROADCAST, PBT_APMRESUMESUSPEND);
        assert!(session.take_interruption());
        assert!(!session.take_interruption());
        assert!(session.take_refresh());
        assert!(!session.inactive());
    }
}
