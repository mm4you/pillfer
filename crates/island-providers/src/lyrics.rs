use island_core::LyricLine;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibResponse {
    synced_lyrics: Option<String>,
}

static CACHE: std::sync::OnceLock<Mutex<HashMap<String, Vec<LyricLine>>>> =
    std::sync::OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Vec<LyricLine>>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let trimmed = raw.trim();
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(close) = trimmed.find(']') else {
            continue;
        };
        let tag = &trimmed[1..close];
        let text = trimmed[close + 1..].trim();
        if text.is_empty() {
            continue;
        }
        if let Some(ms) = parse_timestamp_ms(tag) {
            lines.push(LyricLine {
                time_ms: ms,
                text: text.to_string(),
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

fn parse_timestamp_ms(tag: &str) -> Option<i64> {
    let (mins_s, rest) = tag.split_once(':')?;
    let mins: i64 = mins_s.trim().parse().ok()?;
    let (secs_s, frac_s) = match rest.split_once('.') {
        Some((s, f)) => (s, f),
        None => (rest, "0"),
    };
    let secs: i64 = secs_s.trim().parse().ok()?;
    let frac_trimmed = &frac_s.trim()[..frac_s.trim().len().min(3)];
    let frac_ms: i64 = match frac_trimmed.len() {
        0 => 0,
        1 => frac_trimmed.parse::<i64>().ok()? * 100,
        2 => frac_trimmed.parse::<i64>().ok()? * 10,
        _ => frac_trimmed.parse::<i64>().ok()?,
    };
    Some(mins * 60_000 + secs * 1_000 + frac_ms)
}

pub async fn fetch_synced_lyrics(title: &str, artist: &str, duration_ms: i64) -> Vec<LyricLine> {
    if title.trim().is_empty() {
        return Vec::new();
    }
    let key = format!("{}|{}", title.to_lowercase(), artist.to_lowercase());
    if let Ok(guard) = cache().lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }

    let client = match reqwest::Client::builder()
        .user_agent("AetherIsland/0.1 (Windows Dynamic Island)")
        .timeout(std::time::Duration::from_secs(5))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let dur_sec = (duration_ms / 1000).max(0);
    let mut parsed = Vec::new();
    let get_resp = client
        .get("https://lrclib.net/api/get")
        .query(&[
            ("track_name", title),
            ("artist_name", artist),
            ("duration", &dur_sec.to_string()),
        ])
        .send()
        .await;

    if let Ok(resp) = get_resp {
        if resp.status().is_success() {
            if let Ok(body) = resp.json::<LrcLibResponse>().await {
                if let Some(lrc) = body.synced_lyrics {
                    parsed = parse_lrc(&lrc);
                }
            }
        }
    }

    if parsed.is_empty() {
        if let Ok(resp) = client
            .get("https://lrclib.net/api/search")
            .query(&[("q", format!("{artist} {title}").trim())])
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(items) = resp.json::<Vec<LrcLibResponse>>().await {
                    for item in items {
                        if let Some(lrc) = item.synced_lyrics {
                            let p = parse_lrc(&lrc);
                            if !p.is_empty() {
                                parsed = p;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(mut guard) = cache().lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(key, parsed.clone());
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parses_sorted_timestamps() {
        let sample = "[00:12.50] Second line\n[00:05.2] First line\n[ar:Artist]\n";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 5_200);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[1].time_ms, 12_500);
        assert_eq!(lines[1].text, "Second line");
    }
}
