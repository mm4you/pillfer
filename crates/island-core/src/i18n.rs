use crate::Config;
use std::collections::HashMap;

type Messages = HashMap<String, String>;
const EN: &str = include_str!("../../../locales/en.toml");
const VI: &str = include_str!("../../../locales/vi.toml");

pub struct Locale(Messages);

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
        Self(messages)
    }

    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.0.get(key).map(String::as_str).unwrap_or(key)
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
    fn literal_ui_keys_exist() {
        let en: Messages = toml::from_str(EN).unwrap();
        for source in [
            include_str!("palette.rs"),
            include_str!("../../island-render/src/ui_pass/flyout.rs"),
            include_str!("../../island-platform/src/tray_flyout.rs"),
            include_str!("../../island-render/src/ui_pass.rs"),
            include_str!("../../island-render/src/ui_pass/camera.rs"),
            include_str!("../../island-platform/src/window.rs"),
            include_str!("../../island-platform/src/tray.rs"),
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
            for marker in [".t(\"", ".format(\""] {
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
