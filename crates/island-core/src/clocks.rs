use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerSpec {
    pub seconds: u64,
    pub label: String,
}

impl TimerSpec {
    pub fn parse(input: &str) -> Option<Self> {
        let s = input.trim();
        let n = s.find(|c: char| !c.is_ascii_digit())?;
        let value = s[..n].parse::<u64>().ok()?;
        let tail = s[n..].trim_start();
        let split = tail.find(char::is_whitespace).unwrap_or(tail.len());
        let factor = match tail[..split].to_lowercase().as_str() {
            "s" | "sec" | "seconds" | "giây" | "giay" => 1,
            "m" | "min" | "minutes" | "phút" | "phut" => 60,
            "h" | "hr" | "hours" | "giờ" | "gio" => 3600,
            _ => return None,
        };
        let seconds = value.checked_mul(factor)?;
        if !(1..=86400).contains(&seconds) {
            return None;
        }
        let label = tail[split..].trim();
        if label.starts_with("to ") || label.starts_with("->") {
            return None;
        }
        Some(Self {
            seconds,
            label: label.chars().take(100).collect(),
        })
    }
}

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

#[derive(Default)]
pub struct Clocks {
    timer: Option<TimerSpec>,
    countdown: Watch,
    pub stopwatch: Watch,
    pub finished: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub remaining: Option<u64>,
    pub elapsed: u64,
    pub utc_minute: u64,
}

impl Clocks {
    pub fn timer(&self) -> Option<&TimerSpec> {
        self.timer.as_ref()
    }
    pub fn timer_running(&self) -> bool {
        self.countdown.running()
    }
    pub fn active(&self) -> bool {
        self.timer_running() || self.stopwatch.running()
    }
    pub fn start(&mut self, spec: TimerSpec, now: Instant) {
        self.timer = Some(spec);
        self.finished = false;
        self.countdown.reset();
        self.countdown.toggle(now);
    }
    pub fn toggle_timer(&mut self, now: Instant) {
        if self.timer.is_none() {
            return;
        }
        if self.finished {
            self.countdown.reset();
            self.finished = false;
        }
        self.countdown.toggle(now);
    }
    pub fn clear(&mut self) {
        self.timer = None;
        self.countdown.reset();
        self.finished = false;
    }
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.timer_running()
            && self
                .timer
                .as_ref()
                .is_some_and(|spec| self.countdown.elapsed(now).as_secs() >= spec.seconds)
        {
            self.countdown.toggle(now);
            self.finished = true;
            return true;
        }
        false
    }
    pub fn read(&self, now: Instant) -> Reading {
        Reading {
            remaining: self.timer.as_ref().map(|spec| {
                spec.seconds
                    .saturating_sub(self.countdown.elapsed(now).as_secs())
            }),
            elapsed: self.stopwatch.elapsed(now).as_secs(),
            utc_minute: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                / 60
                % 1440,
        }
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

pub fn world_time(utc_minute: u64, offset: u64) -> String {
    let t = (utc_minute + offset) % 1440;
    format!("{:02}:{:02}", t / 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_shortcuts_without_consuming_conversions() {
        for (s, secs, label) in [
            ("5m", 300, ""),
            ("90s", 90, ""),
            ("15m nghỉ", 900, "nghỉ"),
            ("2 giờ họp", 7200, "họp"),
            ("1H", 3600, ""),
        ] {
            let spec = TimerSpec::parse(s).unwrap();
            assert_eq!((spec.seconds, spec.label.as_str()), (secs, label));
        }
        for s in [
            "0s",
            "25h",
            "1.5m",
            "12 m to ft",
            "5mb",
            "18446744073709551615h",
            "-5m",
            "2m30s",
        ] {
            assert!(TimerSpec::parse(s).is_none());
        }
    }
    #[test]
    fn precise_pause_and_resume_independent_of_frames() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut c = Clocks::default();
        c.start(TimerSpec::parse("5s test").unwrap(), t);
        c.stopwatch.toggle(t);
        c.toggle_timer(at(450));
        assert!(!c.tick(at(18000)));
        assert_eq!(c.read(at(18000)).remaining, Some(5));
        c.toggle_timer(at(18000));
        c.stopwatch.toggle(at(18750));
        assert!(!c.tick(at(22549)));
        assert!(c.tick(at(22550)));
        assert!(!c.tick(at(23000)));
        assert_eq!(c.read(at(23000)).elapsed, 18);
        assert_eq!(c.read(at(23000)).remaining, Some(0));
        c.toggle_timer(at(24000));
        assert_eq!(c.read(at(24000)).remaining, Some(5));
        c.clear();
        assert_eq!(c.read(at(24000)).remaining, None);
        assert_eq!(c.stopwatch.elapsed(at(24000)), Duration::from_millis(18750));
    }
    #[test]
    fn clock_rollover_and_hour_labels() {
        assert_eq!(world_time(1439, 540), "08:59");
        assert_eq!(world_time(1200, 330), "01:30");
        assert_eq!(duration_text(90), "01:30");
        assert_eq!(duration_text(86400), "24:00:00");
    }
}
