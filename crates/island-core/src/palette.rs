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
    pub fn build() -> Self {
        let mut items = vec![
            IndexedItem {
                name: "OCR Screenshot".into(),
                lower: "ocr screenshot snip text capture".into(),
                subtitle: "Region snip + Windows OCR (Ctrl+Shift+O)".into(),
                action: PaletteAction::Builtin(BuiltinCmd::TriggerOcr),
            },
            IndexedItem {
                name: "Toggle MacBook Notch / Floating Pill".into(),
                lower: "notch pill shape macbook floating".into(),
                subtitle: "Switch Pillfer island geometry".into(),
                action: PaletteAction::Builtin(BuiltinCmd::ToggleShape),
            },
            IndexedItem {
                name: "Toggle Liquid Glass / Obsidian".into(),
                lower: "glass liquid obsidian dark material style".into(),
                subtitle: "Switch glass refraction or pitch-black mode".into(),
                action: PaletteAction::Builtin(BuiltinCmd::ToggleMaterial),
            },
            IndexedItem {
                name: "Pomodoro Start / Pause".into(),
                lower: "pomodoro focus timer start pause".into(),
                subtitle: "Toggle Focus countdown timer".into(),
                action: PaletteAction::Builtin(BuiltinCmd::TogglePomodoro),
            },
            IndexedItem {
                name: "File Shelf".into(),
                lower: "shelf file drop stash".into(),
                subtitle: "Open drag-and-drop File Shelf".into(),
                action: PaletteAction::Builtin(BuiltinCmd::OpenShelf),
            },
            IndexedItem {
                name: "Clipboard History".into(),
                lower: "clipboard clips paste history".into(),
                subtitle: "Open recent clipboard items".into(),
                action: PaletteAction::Builtin(BuiltinCmd::OpenClips),
            },
            IndexedItem {
                name: "Toggle Vinyl Record Art".into(),
                lower: "vinyl record spinning disc album".into(),
                subtitle: "Toggle spinning vinyl artwork in Media".into(),
                action: PaletteAction::Builtin(BuiltinCmd::ToggleVinyl),
            },
            IndexedItem {
                name: "Windows Terminal".into(),
                lower: "terminal wt powershell cmd shell".into(),
                subtitle: "Launch Windows Terminal".into(),
                action: PaletteAction::Builtin(BuiltinCmd::OpenTerminal),
            },
            IndexedItem {
                name: "File Explorer".into(),
                lower: "explorer files folder".into(),
                subtitle: "Open Windows File Explorer".into(),
                action: PaletteAction::Builtin(BuiltinCmd::OpenExplorer),
            },
            IndexedItem {
                name: "Windows Settings".into(),
                lower: "settings system control".into(),
                subtitle: "Open Windows Settings".into(),
                action: PaletteAction::Builtin(BuiltinCmd::OpenSettings),
            },
            IndexedItem {
                name: "Lock PC".into(),
                lower: "lock screen workstation".into(),
                subtitle: "Lock Windows session immediately".into(),
                action: PaletteAction::Builtin(BuiltinCmd::LockWorkstation),
            },
        ];

        let mut seen = std::collections::HashSet::<String>::new();
        for root in start_menu_roots() {
            scan_lnk_dir(&root, 0, &mut items, &mut seen);
        }
        Self { items }
    }

    pub fn search(&self, query: &str) -> Vec<PaletteEntry> {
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
                subtitle: format!("Copy result for \"{q}\""),
                action: PaletteAction::CopyText(formatted),
            });
        }

        if let Some(rest) = q.strip_prefix("web ").or_else(|| q.strip_prefix('?')) {
            let term = rest.trim();
            if !term.is_empty() {
                out.push(PaletteEntry {
                    title: format!("Search Google: {term}"),
                    subtitle: "Open in default browser".into(),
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

        let ql = q.to_lowercase();
        let mut scored: Vec<(i32, &IndexedItem)> = self
            .items
            .iter()
            .filter_map(|item| {
                let name_l = item.name.to_lowercase();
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
                title: format!("Search Google: {q}"),
                subtitle: "No local match — press Enter to search web".into(),
                action: PaletteAction::OpenUrl(format!(
                    "https://www.google.com/search?q={}",
                    urlencoded(q)
                )),
            });
        }
        out
    }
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
                subtitle: "Application".into(),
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
    use super::eval_math;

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
