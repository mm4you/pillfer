use crate::Config;
use std::collections::HashMap;

type Messages = HashMap<String, String>;
const EN: &str = include_str!("../../../locales/en.toml");
const VI: &str = include_str!("../../../locales/vi.toml");

pub struct Locale(Messages);

impl Locale {
    pub fn load(preference: &str, ui_language: u16) -> Self {
        let code = match preference {
            "auto" if ui_language & 0x3ff == 0x2a => "vi",
            "auto" => "en",
            other if !other.is_empty() && other.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => other,
            _ => "en",
        };
        let dir = Config::app_dir().join("locales");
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
