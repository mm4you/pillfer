#[derive(Debug, Clone)]
pub struct Notice {
    pub id: u32,
    pub app_id: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub meeting_url: Option<String>,
    pub created_ticks: i64,
}

pub const PILLFER_UPDATE_APP_ID: &str = "pillfer-update";

impl Notice {
    pub fn is_pillfer_update(&self) -> bool {
        self.app_id == PILLFER_UPDATE_APP_ID
    }
}

pub fn accepts(allow: &[String], mute: &[String], app: &str, id: &str) -> bool {
    let app = app.trim().to_lowercase();
    let id = id.trim().to_lowercase();
    let matches = |value: &String| {
        let key = value.trim().to_lowercase();
        !key.is_empty() && (key == app || key == id)
    };
    !mute.iter().any(matches) && (allow.is_empty() || allow.iter().any(matches))
}

#[derive(Default)]
pub struct Banner {
    pub active: Option<Notice>,
    pub remaining: f32,
    pub elapsed: f32,
    queue: std::collections::VecDeque<Notice>,
}

impl Banner {
    pub fn push(&mut self, notice: Notice) {
        if self.active.as_ref().is_some_and(|n| n.id == notice.id) {
            self.active = Some(notice);
            self.remaining = 4.0;
            self.elapsed = 0.0;
            return;
        }
        self.queue.retain(|n| n.id != notice.id);
        if self.queue.len() >= 4 {
            self.queue.pop_front();
        }
        self.queue.push_back(notice);
        self.show_next();
    }

    fn show_next(&mut self) {
        if self.active.is_none() {
            self.active = self.queue.pop_front();
            self.remaining = 4.0;
            self.elapsed = 0.0;
        }
    }

    pub fn dismiss(&mut self, id: u32) -> Option<Notice> {
        self.queue.retain(|n| n.id != id);
        if self.active.as_ref()?.id != id {
            return None;
        }
        let removed = self.active.take();
        self.show_next();
        removed
    }

    pub fn tick(&mut self, dt: f32, paused: bool) {
        self.elapsed += dt;
        if paused {
            return;
        }
        if let Some(notice) = &self.active {
            self.remaining -= dt;
            if self.remaining <= 0.0 {
                self.dismiss(notice.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_overrides_allow_by_id_or_display_name() {
        let allow = vec!["Teams".to_owned()];
        assert!(accepts(&allow, &[], " Teams ", "id"));
        assert!(!accepts(&allow, &["ID".into()], "teams", "id"));
        assert!(!accepts(&allow, &[], "Other Teams", "id"));
        assert!(accepts(&[], &[], "Calendar", "id"));
    }

    #[test]
    fn hover_pauses_and_dismiss_cannot_open_the_next_notice() {
        let mut banner = Banner::default();
        for id in 1..=3 {
            banner.push(Notice {
                id,
                app: String::new(),
                app_id: String::new(),
                title: String::new(),
                body: String::new(),
                meeting_url: None,
                created_ticks: 0,
            });
        }
        banner.tick(3.9, false);
        banner.tick(10.0, true);
        assert_eq!(banner.active.as_ref().unwrap().id, 1);
        banner.tick(0.2, false);
        assert!(banner.dismiss(1).is_none());
        assert_eq!(banner.dismiss(2).unwrap().id, 2);
        assert_eq!(banner.active.as_ref().unwrap().id, 3);
        banner.tick(4.0, false);
        assert!(banner.active.is_none());
    }
}
