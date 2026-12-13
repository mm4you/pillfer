use crate::{PaletteAction, PaletteEntry, i18n::Locale};

#[derive(Clone, Debug, PartialEq)]
pub enum Lookup {
    Currency {
        amount: f64,
        from: String,
        to: String,
    },
    Translate {
        text: String,
        to_english: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub text: String,
    pub source: String,
}

pub fn number(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    if n.abs() < 0.000001 || n.abs() >= 1e15 {
        return format!("{n:.6e}");
    }
    format!("{n:.8}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

// Dimension, multiplier and offset into the base unit.
fn unit(s: &str) -> Option<(&'static str, f64, f64)> {
    Some(match s {
        "m" => ("length", 1., 0.),
        "km" => ("length", 1000., 0.),
        "mm" => ("length", 0.001, 0.),
        "cm" => ("length", 0.01, 0.),
        "mi" | "mile" | "miles" => ("length", 1609.344, 0.),
        "ft" | "feet" => ("length", 0.3048, 0.),
        "in" | "inch" => ("length", 0.0254, 0.),
        "kg" => ("mass", 1., 0.),
        "g" => ("mass", 0.001, 0.),
        "lb" | "lbs" => ("mass", 0.45359237, 0.),
        "oz" => ("mass", 0.028349523125, 0.),
        "c" | "°c" => ("temp", 1., 0.),
        "f" | "°f" => ("temp", 5. / 9., -32. * 5. / 9.),
        "k" => ("temp", 1., -273.15),
        "b" => ("bytes", 1., 0.),
        "kb" => ("bytes", 1e3, 0.),
        "mb" => ("bytes", 1e6, 0.),
        "gb" => ("bytes", 1e9, 0.),
        "tb" => ("bytes", 1e12, 0.),
        "kib" => ("bytes", 1024., 0.),
        "mib" => ("bytes", 1048576., 0.),
        "gib" => ("bytes", 1073741824., 0.),
        "s" => ("time", 1., 0.),
        "min" => ("time", 60., 0.),
        "h" => ("time", 3600., 0.),
        _ => return None,
    })
}

fn message(text: &str) -> PaletteEntry {
    PaletteEntry {
        title: text.into(),
        subtitle: String::new(),
        action: PaletteAction::Noop,
    }
}

pub fn parse(q: &str, locale: &Locale) -> Option<PaletteEntry> {
    if let Some(rest) = q.strip_prefix("tr ").or_else(|| q.strip_prefix("TR ")) {
        let rest = rest.trim();
        let (text, to_english) = if let Some(text) = rest.strip_prefix("en:") {
            (text.trim(), true)
        } else if let Some(text) = rest.strip_prefix("vi:") {
            (text.trim(), false)
        } else {
            (
                rest,
                rest.chars().any(|ch| !ch.is_ascii() && ch.is_alphabetic()),
            )
        };
        if text.is_empty() || text.len() > 500 {
            return Some(message(locale.t("tr_limit")));
        }
        return Some(PaletteEntry {
            title: format!(
                "{} · MyMemory",
                locale.t(if to_english { "tr_en" } else { "tr_vi" })
            ),
            subtitle: locale.t("tr_send").into(),
            action: PaletteAction::Lookup(Lookup::Translate {
                text: text.into(),
                to_english,
            }),
        });
    }
    let lower = q.to_lowercase();
    let mut parts = lower.split_whitespace();
    let amount = parts.next()?.replace(',', ".").parse::<f64>().ok()?;
    let from = parts.next()?;
    if !matches!(parts.next()?, "to" | "sang" | "→" | "->") {
        return None;
    }
    let to = parts.next()?;
    if !amount.is_finite() || parts.next().is_some() {
        return Some(message(locale.t("bad_units")));
    }
    if let (Some((a, x, u)), Some((b, y, v))) = (unit(from), unit(to)) {
        if a != b {
            return Some(message(locale.t("bad_units")));
        }
        let result = (amount * x + (u - v)) / y;
        if !result.is_finite() {
            return Some(message(locale.t("bad_units")));
        }
        let value = number(if result.abs() < 1e-12 { 0. } else { result });
        return Some(PaletteEntry {
            title: format!("= {value} {to}"),
            subtitle: locale.t("cmd_copy").into(),
            action: PaletteAction::CopyText(value),
        });
    }
    if [from, to]
        .iter()
        .all(|s| s.len() == 3 && s.bytes().all(|c| c.is_ascii_alphabetic()) && unit(s).is_none())
    {
        return Some(PaletteEntry {
            title: format!(
                "{} {} → {}",
                number(amount),
                from.to_uppercase(),
                to.to_uppercase()
            ),
            subtitle: locale.t("rate_check").into(),
            action: PaletteAction::Lookup(Lookup::Currency {
                amount,
                from: from.into(),
                to: to.into(),
            }),
        });
    }
    Some(message(locale.t("bad_units")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_conversions() {
        let locale = Locale::load("vi", 0);
        for (q, result) in [
            ("12 km to mi", "7.45645431"),
            ("32 C to F", "89.6"),
            ("32 °F to °C", "0"),
            ("500 MB to GB", "0.5"),
            ("1,5 GiB sang MiB", "1536"),
            ("-40 C to F", "-40"),
        ] {
            let entry = parse(q, &locale).unwrap();
            assert!(
                matches!(entry.action,PaletteAction::CopyText(ref v) if v==result),
                "{q} {:?}",
                entry.action
            );
        }
        assert!(matches!(
            parse("1 m to kg", &locale).unwrap().action,
            PaletteAction::Noop
        ));
        assert!(matches!(
            parse("100 USD to VND", &locale).unwrap().action,
            PaletteAction::Lookup(Lookup::Currency { .. })
        ));
        for (q, expected) in [
            ("tr chào bạn", true),
            ("tr hello", false),
            ("tr en: xin chao", true),
        ] {
            assert!(
                matches!(parse(q,&locale).unwrap().action,PaletteAction::Lookup(Lookup::Translate{to_english,..}) if to_english==expected)
            );
        }
    }
}
