use crate::Config;
use std::collections::HashMap;

type Messages = HashMap<String, String>;
const EN: &str = include_str!("../../../locales/en.toml");
const VI: &str = include_str!("../../../locales/vi.toml");

pub struct Locale {
    messages: Messages,
    percentages: String,
    percent_offsets: [u16; 102],
    focus_presets: [(u32, String); 4],
}

impl Locale {
    pub fn load(preference: &str, ui_language: u16) -> Self {
        Self::from_dir(preference, ui_language, &Config::app_dir().join("locales"))
    }

    fn from_dir(preference: &str, ui_language: u16, dir: &std::path::Path) -> Self {
        let code = match preference {
            "auto" if ui_language & 0x3ff == 0x2a => "vi",
            "auto" => "en",
            other if !other.is_empty() && other.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => other,
            _ => "en",
        };
        let mut messages: Messages = toml::from_str(EN).expect("embedded English locale");
        let mut overlay = |lang: &str, builtin: Option<&str>| {
            if let Some(text) = builtin {
                messages.extend(toml::from_str::<Messages>(text).expect("embedded locale"));
            }
            if let Ok(text) = std::fs::read_to_string(dir.join(format!("{lang}.toml"))) {
                if let Ok(custom) = toml::from_str::<Messages>(&text) {
                    messages.extend(custom);
                }
            }
        };
        overlay("en", None);
        if code != "en" {
            overlay(code, (code == "vi").then_some(VI));
        }
        let focus_presets = [15, 25, 45, 60].map(|minutes| {
            let label = messages["duration_minutes"].replace("{count}", &minutes.to_string());
            (minutes, label)
        });
        // Keep repeated slider and telemetry frames allocation-free for these labels.
        let template = &messages["percent_label"];
        let (prefix, suffix) = template.split_once("{value}")
            .filter(|(_, suffix)| template.len() <= 32 && !suffix.contains("{value}"))
            .unwrap_or(("", "%"));
        // One allocation for 101 labels. The template bound keeps byte offsets below u16::MAX.
        let mut percentages = String::with_capacity(101 * (prefix.len() + suffix.len() + 3));
        let mut percent_offsets = [0; 102];
        for n in 0..=100 {
            use std::fmt::Write;
            write!(percentages, "{prefix}{n}{suffix}").unwrap();
            percent_offsets[n + 1] = percentages.len() as u16;
        }
        Self { messages, focus_presets, percentages, percent_offsets }
    }

    pub fn percent(&self, value: u8) -> &str {
        let i = usize::from(value.min(100));
        let offsets = &self.percent_offsets;
        &self.percentages[usize::from(offsets[i])..usize::from(offsets[i + 1])]
    }

    pub fn volume_label(&self, level: f32) -> &str {
        self.percent((level * 100.).round() as u8)
    }

    pub fn focus_presets(&self) -> &[(u32, String); 4] {
        &self.focus_presets
    }

    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.messages.get(key).map(String::as_str).unwrap_or(key)
    }

    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        args.iter().fold(self.t(key).to_owned(), |s, (name, value)| {
            s.replace(&format!("{{{name}}}"), value)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_locales_reload_and_fall_back_without_stale_labels() {
        let dir = std::env::temp_dir().join(format!("pillfer-locale-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let load = |code| Locale::from_dir(code, 0x042a, &dir);
        std::fs::write(dir.join("en.toml"), r#"tools = "My tools""#).unwrap();
        std::fs::write(dir.join("vi.toml"), r#"photo_copy_image = "Sao chép ảnh""#).unwrap();
        assert_eq!(load("auto").t("photo_copy_image"), "Sao chép ảnh");
        assert_eq!(load("en").t("photo_copy_image"), "Copy image");
        assert_eq!(load("vi").t("tools"), "Công cụ");
        std::fs::write(dir.join("vi.toml"), "broken = [").unwrap();
        assert_eq!(load("vi").t("photo_copy_image"), "Chép ảnh");
        std::fs::write(dir.join("fr.toml"), r#"photo_open = "Ouvrir""#).unwrap();
        let custom = load("fr");
        assert_eq!(custom.t("photo_open"), "Ouvrir");
        assert_eq!(custom.t("tools"), "My tools");
        assert_eq!(custom.t("absent"), "absent");
        assert_eq!(load("../vi").t("tools"), "My tools");
        for name in ["en.toml", "vi.toml", "fr.toml"] {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn percent_labels_follow_locale_and_round_consistently() {
        let dir = tempfile::tempdir().unwrap();
        for code in ["vi", "en"] {
            let lang = Locale::from_dir(code, 0, dir.path());
            for n in 0..=100 {
                let label = lang.volume_label(n as f32 / 100.);
                assert_eq!(label, format!("{n}%"));
                assert!(std::ptr::eq(label, lang.percent(n)));
            }
            assert_eq!(lang.volume_label(0.625), "63%");
            assert_eq!(lang.volume_label(-0.01), "0%");
            assert_eq!(lang.volume_label(1.01), "100%");
        }
        let path = dir.path().join("fr.toml");
        std::fs::write(&path, r#"percent_label = "{value} %""#).unwrap();
        assert_eq!(Locale::from_dir("fr", 0, dir.path()).volume_label(0.625), "63 %");
        std::fs::write(path, r#"percent_label = "%""#).unwrap();
        assert_eq!(Locale::from_dir("fr", 0, dir.path()).percent(80), "80%");
    }

    #[test]
    fn focus_presets_follow_the_loaded_language() {
        let dir = tempfile::tempdir().unwrap();
        for (code, label) in [("vi", "60 phút"), ("en", "60 min")] {
            let locale = Locale::from_dir(code, 0, dir.path());
            assert_eq!(locale.focus_presets()[3], (60, label.into()));
        }
        std::fs::write(dir.path().join("vi.toml"), r#"duration_minutes = "Phút {count}""#).unwrap();
        let custom = Locale::from_dir("vi", 0, dir.path());
        assert_eq!(custom.focus_presets()[0], (15, "Phút 15".into()));
    }

    #[test]
    fn output_switch_details_follow_the_current_language() {
        let dir = tempfile::tempdir().unwrap();
        let en = Locale::from_dir("en", 0, dir.path());
        let vi = Locale::from_dir("vi", 0, dir.path());
        let selected = Ok("Studio Headphones".to_owned());
        let failed = Err(());
        let message = crate::audio_output::switch_message;
        assert_eq!(message(&en, &selected), ("Switched to", "Studio Headphones"));
        assert_eq!(message(&vi, &selected), ("Đã chuyển sang", "Studio Headphones"));
        assert_eq!(message(&en, &failed), ("Cannot switch output", "Check the device and try again"));
        assert_eq!(message(&vi, &failed), ("Không thể chuyển đầu ra", "Kiểm tra thiết bị rồi thử lại"));
    }

    #[test]
    fn literal_ui_keys_exist() {
        let en: Messages = toml::from_str(EN).unwrap();
        for source in [
            include_str!("palette.rs"),
            include_str!("../../island-render/src/ui_pass/flyout.rs"),
            include_str!("../../island-platform/src/tray_flyout.rs"),
            include_str!("../../island-render/src/ui_pass.rs"),
            include_str!("../../island-render/src/ui_pass/camera.rs"),
            include_str!("../../island-render/src/ui_pass/quick.rs"),
            include_str!("../../island-render/src/ui_pass/notes.rs"),
            include_str!("../../island-platform/src/window.rs"),
            include_str!("../../island-platform/src/tray.rs"),
            include_str!("audio_output.rs"),
        ] {
            // Guard direct text labels. Symbols and standard format names are language-neutral.
            for call in source.split("draw_text(").skip(1) {
                let Some((_, text)) = call.split_once(',') else { continue };
                if let Some(literal) = text.trim_start().strip_prefix('"') {
                    let label = literal.split('"').next().unwrap();
                    assert!(label == "QR" || !label.chars().any(char::is_alphabetic),
                        "Move the label {label:?} to locales");
                }
            }
            for marker in [".t(\"", ".format(\"", "ToastText::Key(\"", "ToastText::Template(\""] {
                for part in source.split(marker).skip(1) {
                    let key = part.split('"').next().unwrap();
                    assert!(en.contains_key(key), "Missing translation for {key}");
                }
            }
        }
    }

    #[test]
    fn builtin_keys_and_parameters_match() {
        let en: Messages = toml::from_str(EN).unwrap();
        let vi: Messages = toml::from_str(VI).unwrap();
        assert_eq!(en.len(), vi.len());
        fn params(s: &str) -> Vec<&str> {
            let mut keys: Vec<_> = s.split('{').skip(1)
                .map(|part| part.split_once('}').unwrap().0).collect();
            keys.sort_unstable();
            keys
        }
        for (key, label) in en {
            assert!(!vi[&key].is_empty());
            assert_eq!(params(&label), params(&vi[&key]), "{key}");
        }
    }
}
