use crate::ToastState;
use std::collections::VecDeque;

/// Only the newest routine status matters. Retain up to three distinct
/// failures in arrival order so a successful action cannot bury a failure.
#[derive(Default)]
pub struct Feedback {
    errors: VecDeque<ToastState>,
    status: Option<ToastState>,
    presented: bool,
    changed: bool,
}

impl Feedback {
    pub fn push(&mut self, message: ToastState) {
        if message.error {
            // Even a duplicate error supersedes a pending success.
            self.status = None;
            if self
                .errors
                .iter()
                .any(|e| e.title == message.title && e.body == message.body)
            {
                return;
            }
            if self.errors.len() == 3 {
                self.errors.remove(1);
            }
            if self.errors.is_empty() {
                self.invalidate();
            }
            self.errors.push_back(message);
        } else {
            if self.errors.is_empty() {
                self.invalidate();
            }
            self.status = Some(message);
        }
    }

    fn invalidate(&mut self) {
        self.presented = false;
        self.changed = true;
    }

    pub fn current(&self) -> Option<&ToastState> {
        self.errors.front().or(self.status.as_ref())
    }

    pub fn is_presented(&self) -> bool {
        self.presented && self.current().is_some()
    }

    pub fn presented(&mut self, visible: bool) {
        self.presented = visible;
    }

    /// Returns true when a new frame is required, including transitions
    /// between two messages with identical layout.
    pub fn tick(&mut self, dt: f32, paused: bool) -> bool {
        if self.presented && !paused {
            if let Some(error) = self.errors.front_mut() {
                if !error.tick(dt, false) {
                    self.errors.pop_front();
                    self.invalidate();
                }
            } else if self.status.as_mut().is_some_and(|s| !s.tick(dt, false)) {
                self.status = None;
                self.invalidate();
            }
        }
        std::mem::take(&mut self.changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ToastText, i18n::Locale};
    fn message(body: &str, error: bool) -> ToastState {
        ToastState {
            title: "Test".into(),
            body: body.into(),
            error,
            remaining_sec: 2.,
        }
    }

    #[test]
    fn hidden_or_unpresented_feedback_does_not_expire() {
        let mut q = Feedback::default();
        q.push(message("failed", true));
        assert!(q.tick(6., false));
        assert!(!q.tick(6., false));
        q.presented(true);
        assert!(!q.tick(6., true));
        assert!(!q.tick(1., false));
        q.push(message("success", false));
        q.push(message("failed", true));
        assert!(q.tick(1., false));
        assert!(q.current().is_none());
    }

    #[test]
    fn fresh_status_follows_errors_and_replaces_stale_values() {
        let mut q = Feedback::default();
        q.push(message("old success", false));
        q.push(message("failed", true));
        q.push(message("on", false));
        q.push(message("off", false));
        for expected in ["failed", "off"] {
            assert_eq!(q.current().unwrap().body, expected.into());
            q.presented(true);
            assert!(q.tick(2., false));
            assert!(!q.tick(5., false));
        }
        assert!(q.current().is_none());
    }

    #[test]
    fn burst_retains_the_visible_error_and_two_recent_failures() {
        let mut q = Feedback::default();
        for body in ["a", "b", "c", "d", "d"] {
            q.push(message(body, true));
        }
        for expected in ["a", "c", "d"] {
            assert_eq!(q.current().unwrap().body, expected.into());
            q.presented(true);
            assert!(q.tick(2., false));
        }
        assert!(q.current().is_none());
    }

    #[test]
    fn visible_and_queued_feedback_use_the_current_locale() {
        let vi = Locale::load("vi", 0);
        let en = Locale::load("en", 0);
        let mut q = Feedback::default();
        let check_error = ToastState {
            title: "Pillfer".into(),
            body: ToastText::Key("update_check_failed"),
            error: true,
            remaining_sec: 4.,
        };
        q.push(check_error.clone());
        q.push(ToastState {
            title: ToastText::Key("update_install_failed"),
            body: ToastText::Key("update_open_releases"),
            error: true,
            remaining_sec: 7.,
        });
        assert!(q.tick(0., false));
        q.presented(true);
        assert!(!q.tick(1., false));
        for locale in [&vi, &en] {
            let current = q.current().unwrap();
            assert_eq!(current.label(locale), format!("Pillfer · {}", locale.t("update_check_failed")));
            assert_eq!(current.remaining_sec, 3.);
        }
        q.push(check_error);
        assert!(q.tick(3., false));
        q.push(ToastState {
            title: ToastText::Template("agent_completed", "name", "Codex".into()),
            body: "Workspace A".into(),
            error: false,
            remaining_sec: 3.,
        });
        for locale in [&en, &vi] {
            assert_eq!(q.current().unwrap().label(locale), format!("{} · {}",
                locale.t("update_install_failed"), locale.t("update_open_releases")));
        }
        q.presented(true);
        assert!(q.tick(7., false));
        for locale in [&en, &vi] {
            assert_eq!(q.current().unwrap().label(locale), format!("{} · Workspace A",
                locale.format("agent_completed", &[("name", "Codex")])));
        }
    }
}
