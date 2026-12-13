use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Watch {
    accumulated: Duration,
    start: Option<Instant>,
}

impl Watch {
    pub fn running(&self) -> bool {
        self.start.is_some()
    }
    pub fn elapsed(&self, now: Instant) -> Duration {
        self.accumulated
            + self
                .start
                .map_or(Duration::ZERO, |t| now.saturating_duration_since(t))
    }
    pub fn toggle(&mut self, now: Instant) {
        if self.running() {
            self.accumulated = self.elapsed(now);
            self.start = None;
        } else {
            self.start = Some(now);
        }
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

pub fn duration_text(seconds: u64) -> String {
    if seconds >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
#[test]
fn stopwatch_keeps_elapsed_time_while_paused() {
    let mut watch = Watch::default();
    let start = Instant::now();
    watch.toggle(start);
    watch.toggle(start + Duration::from_secs(9));
    assert_eq!(watch.elapsed(start + Duration::from_secs(15)).as_secs(), 9);
    assert_eq!(duration_text(90), "01:30");
    assert_eq!(duration_text(86400), "24:00:00");
}
