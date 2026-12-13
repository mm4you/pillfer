use crate::state::{BuiltinCmd, PaletteAction, PaletteEntry};
use std::path::{Path, PathBuf};

/// Evaluates simple arithmetic expressions safely (+, -, *, /, %, parentheses, decimals).
/// Returns `None` unless the expression contains at least one operator and parses completely.
pub fn eval_math(expr: &str) -> Option<f64> {
    let trimmed = expr.trim();
    if trimmed.is_empty() || !trimmed.chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '%')) {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut pos = 0usize;
    let val = parse_expr(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_expr(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_term(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs += parse_term(b, pos)?;
            }
            b'-' => {
                *pos += 1;
                lhs -= parse_term(b, pos)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_term(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_factor(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs *= parse_factor(b, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_factor(b, pos)?;
                if rhs.abs() < 1e-12 {
                    return None;
                }
                lhs /= rhs;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_factor(b, pos)?;
                if rhs.abs() < 1e-12 {
                    return None;
                }
                lhs %= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_factor(b: &[u8], pos: &mut usize) -> Option<f64> {
    skip_ws(b, pos);
    if *pos >= b.len() {
        return None;
    }
    match b[*pos] {
        b'+' => {
            *pos += 1;
            parse_factor(b, pos)
        }
        b'-' => {
            *pos += 1;
            Some(-parse_factor(b, pos)?)
        }
        b'(' => {
            *pos += 1;
            let inner = parse_expr(b, pos)?;
            skip_ws(b, pos);
            if *pos < b.len() && b[*pos] == b')' {
                *pos += 1;
                Some(inner)
            } else {
                None
            }
        }
        c if c.is_ascii_digit() || c == b'.' => {
            let start = *pos;
            let mut dot = false;
            while *pos < b.len() {
                let ch = b[*pos];
                if ch.is_ascii_digit() {
                    *pos += 1;
                } else if ch == b'.' && !dot {
                    dot = true;
                    *pos += 1;
                } else {
                    break;
                }
            }
            std::str::from_utf8(&b[start..*pos]).ok()?.parse::<f64>().ok()
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct IndexedItem {
    name: String,
    lower: String,
    subtitle: String,
    action: PaletteAction,
}

pub struct PaletteIndex {
    items: Vec<IndexedItem>,
}

impl PaletteIndex {
    pub fn build(locale: &crate::i18n::Locale) -> Self {
        use BuiltinCmd::*;
        let tools = [
            (OpenNotes, "cmd_notes", "notes todo task checklist ghi chu viec can lam nhac viec", "notes"),
            (OpenShelf, "cmd_shelf", "file shelf drop stash ke file giu tep", "shelf"),
            (OpenClips, "cmd_clips", "clipboard clips paste history lich su sao chep dan", "clips"),
            (TogglePomodoro, "cmd_focus", "pomodoro focus timer start pause tap trung hen gio", "focus"),
            (TriggerOcr, "cmd_ocr", "ocr screenshot snip text capture quet chu chup man hinh", "ocr"),
            (OpenQuickActions, "cmd_quick_actions", "caffeine keep awake sleep chong ngu giu sang man hinh microphone mute tat mic bat mic micro", "system"),
            (ToggleShape, "cmd_shape", "notch pill shape macbook floating hinh dang tai tho", "system"),
            (ToggleMaterial, "cmd_material", "glass liquid obsidian dark material style chat lieu kinh", "system"),
            (ToggleVinyl, "cmd_vinyl", "vinyl record spinning disc album dia than", "media"),
            (OpenTerminal, "cmd_terminal", "terminal wt powershell cmd shell", "cmd_app"),
            (OpenExplorer, "cmd_explorer", "explorer files folder thu muc", "cmd_app"),
            (OpenSettings, "cmd_settings", "settings system control cai dat", "cmd_app"),
            (LockWorkstation, "cmd_lock", "lock screen workstation khoa may", "system"),
        ];
        let mut items = tools.into_iter().map(|(cmd, key, aliases, hint)| IndexedItem {
            name: locale.t(key).into(),
            lower: aliases.into(),
            subtitle: if cmd == TriggerOcr { "Ctrl+Shift+O" } else { locale.t(hint) }.into(),
            action: PaletteAction::Builtin(cmd),
        }).collect::<Vec<_>>();

        let mut seen = std::collections::HashSet::<String>::new();
        for root in start_menu_roots() {
            scan_lnk_dir(&root, 0, &mut items, &mut seen);
        }
        for item in &mut items {
            if matches!(item.action, PaletteAction::LaunchPath(_)) {
                item.subtitle = locale.t("cmd_app").into();
            }
        }
        Self { items }
    }

    pub fn search(&self, query: &str, locale: &crate::i18n::Locale) -> Vec<PaletteEntry> {
        let q = query.trim();
        let mut out = Vec::with_capacity(4);

        if let Some(val) = eval_math(q) {
            let formatted = if (val.fract()).abs() < 1e-9 {
                format!("{}", val.round() as i64)
            } else {
                format!("{val:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
            };
            out.push(PaletteEntry {
                title: format!("= {formatted}"),
                subtitle: locale.t("cmd_copy").into(),
                action: PaletteAction::CopyText(formatted),
            });
        }

        if let Some(rest) = q.strip_prefix("web ").or_else(|| q.strip_prefix('?')) {
            let term = rest.trim();
            if !term.is_empty() {
                out.push(PaletteEntry {
                    title: locale.format("cmd_web", &[("term", term)]),
                    subtitle: locale.t("cmd_browser").into(),
                    action: PaletteAction::OpenUrl(format!(
                        "https://www.google.com/search?q={}",
                        urlencoded(term)
                    )),
                });
            }
        }

        if q.is_empty() {
            for item in self.items.iter().take(4 - out.len()) {
                out.push(PaletteEntry {
                    title: item.name.clone(),
                    subtitle: item.subtitle.clone(),
                    action: item.action.clone(),
                });
            }
            return out;
        }

        let ql = search_key(q);
        let mut scored: Vec<(i32, &IndexedItem)> = self
            .items
            .iter()
            .filter_map(|item| {
                let name_l = search_key(&item.name);
                if name_l.starts_with(&ql) {
                    Some((0, item))
                } else if name_l.contains(&ql) {
                    Some((1, item))
                } else if item.lower.contains(&ql) {
                    Some((2, item))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));

        for (_, item) in scored.into_iter().take(4usize.saturating_sub(out.len())) {
            out.push(PaletteEntry {
                title: item.name.clone(),
                subtitle: item.subtitle.clone(),
                action: item.action.clone(),
            });
        }

        if out.is_empty() {
            out.push(PaletteEntry {
                title: locale.format("cmd_web", &[("term", q)]),
                subtitle: locale.t("cmd_browser").into(),
                action: PaletteAction::OpenUrl(format!(
                    "https://www.google.com/search?q={}",
                    urlencoded(q)
                )),
            });
        }
        out
    }
}

fn search_key(text: &str) -> String {
    text.to_lowercase().chars().filter_map(|c| Some(match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ'
        | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ'
        | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'đ' => 'd',
        '\u{0300}'..='\u{036f}' => return None,
        other => other,
    })).collect()
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(cfg) = dirs::config_dir() {
        roots.push(cfg.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    roots
}

fn scan_lnk_dir(
    dir: &Path,
    depth: usize,
    out: &mut Vec<IndexedItem>,
    seen: &mut std::collections::HashSet<String>,
) {
    if depth > 3 || out.len() >= 180 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            scan_lnk_dir(&p, depth + 1, out, seen);
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let key = stem.to_lowercase();
            if key.contains("uninstall") || key.contains("readme") || !seen.insert(key.clone()) {
                continue;
            }
            out.push(IndexedItem {
                name: stem.to_string(),
                lower: key,
                subtitle: String::new(),
                action: PaletteAction::LaunchPath(p.to_string_lossy().to_string()),
            });
        }
    }
}

fn urlencoded(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_queries_find_tools_in_both_languages() {
        for code in ["vi", "en"] {
            let locale = crate::i18n::Locale::load(code, 0);
            let index = PaletteIndex::build(&locale);
            for (q, cmd) in [
                ("ghi chu", BuiltinCmd::OpenNotes),
                ("Kệ file", BuiltinCmd::OpenShelf),
                ("lich su sao chep", BuiltinCmd::OpenClips),
                ("TẬP TRUNG", BuiltinCmd::TogglePomodoro),
                ("quét chữ", BuiltinCmd::TriggerOcr),
                ("chống ngủ", BuiltinCmd::OpenQuickActions),
                ("tat mic", BuiltinCmd::OpenQuickActions),
                ("caffeine", BuiltinCmd::OpenQuickActions),
            ] {
                assert!(index.search(q, &locale).iter().any(|entry| {
                    matches!(entry.action, PaletteAction::Builtin(action) if action == cmd)
                }), "{code} {q}");
            }
        }
    }

    #[test]
    fn eval_math_handles_precedence_and_rejects_plain_text() {
        assert_eq!(eval_math("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval_math("(10 + 5) / 3"), Some(5.0));
        assert_eq!(eval_math("-4.5 * 2"), Some(-9.0));
        assert_eq!(eval_math("42"), None);
        assert_eq!(eval_math("10 / 0"), None);
        assert_eq!(eval_math("hello + world"), None);
    }
}
