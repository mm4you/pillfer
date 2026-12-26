#[derive(Debug, Clone)]
pub struct Notice {
    pub id: u32,
    pub app_id: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub meeting_url: Option<String>,
    pub created_ticks: i64,
    pub update: Option<UpdateNotice>,
}

pub const UPDATE_NOTICE_ID: u32 = u32::MAX;
pub const PHOTO_NOTICE_ID: u32 = u32::MAX - 1;

#[derive(Debug, Clone)]
pub enum UpdateNotice {
    Checking,
    Current,
    Available(String),
    Downloading,
    Staged,
}

impl Notice {
    pub fn is_saved_photo(&self) -> bool {
        self.id == PHOTO_NOTICE_ID && self.app_id.is_empty()
            && self.meeting_url.is_none() && self.created_ticks == 0
    }

    pub fn photo_saved() -> Self {
        Self {
            id: PHOTO_NOTICE_ID,
            app_id: String::new(),
            app: String::new(),
            title: String::new(),
            body: String::new(),
            meeting_url: None,
            created_ticks: 0,
            update: None,
        }
    }

    pub fn pillfer_update(update: UpdateNotice, release_summary: String) -> Self {
        Self {
            id: UPDATE_NOTICE_ID,
            app_id: String::new(),
            app: "Pillfer".into(),
            title: String::new(),
            body: release_summary,
            meeting_url: None,
            created_ticks: 0,
            update: Some(update),
        }
    }

    pub fn is_pillfer_update(&self) -> bool {
        self.update.is_some()
    }

    pub fn update_text<'a>(&'a self, locale: &'a crate::i18n::Locale) -> (std::borrow::Cow<'a, str>, &'a str) {
        let key = match &self.update {
            Some(UpdateNotice::Checking) => "update_checking",
            Some(UpdateNotice::Current) => "update_current",
            Some(UpdateNotice::Downloading) => "update_downloading",
            Some(UpdateNotice::Staged) => "update_staged",
            Some(UpdateNotice::Available(tag)) => {
                let body = if self.body.is_empty() { locale.t("update_install_hint") } else { &self.body };
                return (format!("{} {tag}", locale.t("update_available")).into(), body);
            }
            None => return (self.title.as_str().into(), &self.body),
        };
        (locale.t(key).into(), &self.body)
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
    revision: u64,
    queue: std::collections::VecDeque<Notice>,
}

impl Banner {
    /// The timer changes every tick. Only a new visible item or an edit
    /// to the current one requires a fresh frame for a static banner.
    pub fn display_key(&self) -> Option<(u32, u64)> {
        self.active.as_ref().map(|notice| (notice.id, self.revision))
    }

    fn replace_active(&mut self, notice: Option<Notice>) {
        self.active = notice;
        self.revision = self.revision.wrapping_add(1);
        self.remaining = 4.0;
        self.elapsed = 0.0;
    }

    pub fn push(&mut self, notice: Notice) {
        if self.active.as_ref().is_some_and(|n| n.id == notice.id) {
            self.replace_active(Some(notice));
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
            let next = self.queue.pop_front();
            self.replace_active(next);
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
    fn active_update_relocalizes_without_restarting_its_timer() {
        let vi = crate::i18n::Locale::load("vi", 0);
        let en = crate::i18n::Locale::load("en", 0);
        let mut banner = Banner::default();
        for (status, key) in [
            (UpdateNotice::Checking, "update_checking"),
            (UpdateNotice::Current, "update_current"),
            (UpdateNotice::Downloading, "update_downloading"),
            (UpdateNotice::Staged, "update_staged"),
        ] {
            banner.push(Notice::pillfer_update(status, String::new()));
            banner.tick(1.0, false);
            let id = banner.display_key();
            let active = banner.active.as_ref().unwrap();
            assert_eq!(active.update_text(&vi), (vi.t(key).into(), ""));
            assert_eq!(active.update_text(&en), (en.t(key).into(), ""));
            assert_eq!(banner.display_key(), id);
            assert_eq!(banner.remaining, 3.0);
        }
        let tag = "v0.3.0";
        let notice = Notice::pillfer_update(UpdateNotice::Available(tag.into()), String::new());
        for locale in [&vi, &en] {
            let (title, body) = notice.update_text(locale);
            assert_eq!(title, format!("{} {tag}", locale.t("update_available")));
            assert_eq!(body, locale.t("update_install_hint"));
        }
        let title = "Release summary";
        let notice = Notice::pillfer_update(UpdateNotice::Available(tag.into()), title.into());
        assert_eq!(notice.update_text(&vi).1, title);
        assert_eq!(notice.update_text(&en).1, title);
    }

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
                update: None,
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
