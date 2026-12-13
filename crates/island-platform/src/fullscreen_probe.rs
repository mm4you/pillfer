use crossbeam_channel::{Receiver, Sender, bounded};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

const INTERVAL: Duration = Duration::from_millis(400);
const MAX_AGE: Duration = Duration::from_secs(2);

// Shell and DWM queries can stall. Never queue another while one is in flight,
// and never join this worker from the window thread.
pub(crate) struct FullscreenProbe {
    requests: Sender<Instant>,
    replies: Receiver<(Instant, bool)>,
    pending: bool,
    last_request: Option<Instant>,
    parked_at: Option<Instant>,
}

impl FullscreenProbe {
    pub fn start(hwnd: HWND) -> Self {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        let raw = hwnd.0 as usize;
        let (probe, requests, replies) = Self::channels();
        if let Err(err) = std::thread::Builder::new()
            .name("fullscreen".into())
            .spawn(move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                for stamp in requests {
                    let active = crate::fullscreen::is_foreground_fullscreen(HWND(raw as _));
                    if replies.send((stamp, active)).is_err() {
                        break;
                    }
                }
                if initialized {
                    unsafe { CoUninitialize() };
                }
            })
        {
            tracing::warn!("Fullscreen detection unavailable: {err}");
        }
        probe
    }

    fn channels() -> (Self, Receiver<Instant>, Sender<(Instant, bool)>) {
        let (requests, rx) = bounded(1);
        let (tx, replies) = bounded(1);
        (
            Self {
                requests,
                replies,
                pending: false,
                last_request: None,
                parked_at: None,
            },
            rx,
            tx,
        )
    }

    pub fn invalidate(&mut self) {
        self.last_request = None;
        self.parked_at = None;
    }

    pub fn poll(&mut self, enabled: bool, now: Instant) -> bool {
        if let Ok((stamp, active)) = self.replies.try_recv() {
            self.pending = false;
            if self.last_request == Some(stamp) {
                self.parked_at = active.then_some(stamp);
            }
        }
        if !enabled {
            self.invalidate();
            return false;
        }
        if !self.pending
            && self
                .last_request
                .is_none_or(|t| now.duration_since(t) >= INTERVAL)
        {
            self.pending = self.requests.try_send(now).is_ok();
            self.last_request = Some(now);
        }
        self.parked_at
            .is_some_and(|t| now.duration_since(t) < MAX_AGE)
    }
}

#[cfg(test)]
#[test]
fn stalled_shell_cannot_block_polling_or_keep_overlay_hidden() {
    let (mut probe, requests, replies) = FullscreenProbe::channels();
    let start = Instant::now();
    assert!(!probe.poll(true, start));
    replies
        .try_send((requests.try_recv().unwrap(), true))
        .unwrap();
    assert!(probe.poll(true, start + INTERVAL));
    let stalled = requests.try_recv().unwrap();
    for n in 0..10000 {
        assert!(!probe.poll(true, start + MAX_AGE + Duration::from_millis(n)));
    }
    assert!(requests.is_empty());
    let now = start + Duration::from_secs(12);
    replies.try_send((stalled, true)).unwrap();
    assert!(!probe.poll(true, now));
    let old_display = requests.try_recv().unwrap();
    probe.invalidate();
    replies.try_send((old_display, true)).unwrap();
    assert!(!probe.poll(true, now + INTERVAL));
    assert!(!probe.poll(false, now + INTERVAL));
}
