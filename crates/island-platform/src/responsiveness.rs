//! Sample progress without taking locks or logging user-provided content.
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const STEPS: &[&str] = &[
    "initialization",
    "graphics setup",
    "Windows messages",
    "provider events",
    "files and shortcuts",
    "tray",
    "displays",
    "controls",
    "notes",
    "fullscreen",
    "layout",
    "capture",
    "render and present",
    "wait",
];

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Step {
    Graphics = 1,
    Messages,
    Events,
    Files,
    Tray,
    Displays,
    Controls,
    Notes,
    Fullscreen,
    Layout,
    Capture,
    Render,
    Wait,
}

pub struct Progress(Arc<AtomicU64>);

impl Progress {
    pub fn start() -> Self {
        let current = Arc::new(AtomicU64::new(0));
        let sample = Arc::downgrade(&current);
        let _ = std::thread::Builder::new()
            .name("pillfer-responsiveness".into())
            .spawn(move || {
                let mut monitor = Monitor::default();
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let Some(current) = sample.upgrade() else {
                        return;
                    };
                    let stamp = current.load(Ordering::Relaxed);
                    match monitor.observe(stamp) {
                        Some(true) => tracing::warn!(
                            step = STEPS[(stamp & 15) as usize],
                            "No UI progress for two samples"
                        ),
                        Some(false) => tracing::info!("UI progress resumed"),
                        None => {}
                    }
                }
            });
        Self(current)
    }

    // Single writer. Include a generation so consecutive frames sampled in
    // the same phase are never mistaken for a stall.
    pub fn mark(&self, step: Step) {
        let next = (self.0.load(Ordering::Relaxed) & !15).wrapping_add(16);
        self.0.store(next | step as u64, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Monitor {
    last: Option<u64>,
    unchanged: u8,
}

impl Monitor {
    fn observe(&mut self, stamp: u64) -> Option<bool> {
        if self.last.replace(stamp) != Some(stamp) {
            let recovered = self.unchanged >= 2;
            self.unchanged = 0;
            return recovered.then_some(false);
        }
        self.unchanged = self.unchanged.saturating_add(1);
        (self.unchanged == 2).then_some(true)
    }
}

#[cfg(test)]
#[test]
fn reports_one_stall_and_one_recovery_without_sampling_text() {
    let mut monitor = Monitor::default();
    for n in 0..100 {
        assert_eq!(monitor.observe(n * 16 + Step::Render as u64), None);
    }
    let stamp = 99 * 16 + Step::Render as u64;
    assert_eq!(monitor.observe(stamp), None);
    assert_eq!(monitor.observe(stamp), Some(true));
    for _ in 0..300 {
        assert_eq!(monitor.observe(stamp), None);
    }
    assert_eq!(monitor.observe(stamp + 16), Some(false));
    assert_eq!(monitor.observe(stamp + 32), None);
}
