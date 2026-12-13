use island_core::conversion::{Answer, Lookup, number};
use serde::Deserialize;
use std::sync::OnceLock;
use std::{collections::HashMap, time::Duration};
use tokio::sync::Mutex;

#[derive(Deserialize)]
struct Rates {
    date: String,
    usd: HashMap<String, f64>,
}
impl Rates {
    fn convert(&self, amount: f64, from: &str, to: &str) -> Option<Answer> {
        let base = *self.usd.get(from)?;
        let dest = *self.usd.get(to)?;
        let value = amount / base * dest;
        if base <= 0. || dest <= 0. || !value.is_finite() {
            return None;
        }
        Some(Answer {
            text: format!("{} {}", number(value), to.to_uppercase()),
            source: self.date.clone(),
        })
    }
}

async fn rates(client: &reqwest::Client) -> Option<Rates> {
    let path = island_core::Config::app_dir().join("currency-usd.json");
    if std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(21600))
    {
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(data) = serde_json::from_slice(&bytes) {
                return Some(data);
            }
        }
    }
    for url in [
        "https://cdn.jsdelivr.net/npm/@fawazahmed0/currency-api@latest/v1/currencies/usd.min.json",
        "https://latest.currency-api.pages.dev/v1/currencies/usd.json",
    ] {
        let Ok(response) = client.get(url).send().await else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let Ok(bytes) = response.bytes().await else {
            continue;
        };
        let Ok(data) = serde_json::from_slice::<Rates>(&bytes) else {
            continue;
        };
        if data.date.len() != 10 || data.usd.get("usd") != Some(&1.) {
            continue;
        }
        let _ = std::fs::create_dir_all(island_core::Config::app_dir());
        let _ = std::fs::write(&path, &bytes);
        return Some(data);
    }
    None
}

pub async fn run(request: Lookup) -> Option<Answer> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(7))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    match request {
        Lookup::Currency { amount, from, to } => {
            static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
            let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().await;
            rates(&client).await?.convert(amount, &from, &to)
        }
        Lookup::Translate { text, to_english } => {
            let pair = if to_english { "vi|en" } else { "en|vi" };
            let result: serde_json::Value = client
                .get("https://api.mymemory.translated.net/get")
                .query(&[("q", text.as_str()), ("langpair", pair)])
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?
                .json()
                .await
                .ok()?;
            if result["responseStatus"].as_i64() != Some(200) {
                return None;
            }
            let text = result["responseData"]["translatedText"].as_str()?.trim();
            if text.is_empty() {
                return None;
            }
            Some(Answer {
                text: text.to_string(),
                source: "MyMemory".into(),
            })
        }
    }
}

#[cfg(test)]
#[test]
fn rate_cross_conversion() {
    let r = Rates {
        date: "2026-01-01".into(),
        usd: HashMap::from([("a".into(), 4.), ("b".into(), 8.)]),
    };
    assert_eq!(r.convert(10., "a", "b").unwrap().text, "20 B");
    assert!(r.convert(10., "x", "a").is_none());
}

#[cfg(test)]
#[test]
#[ignore = "live public services, fixed sample phrase only"]
fn live_lookup() {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let result = run(Lookup::Currency {
            amount: 100.,
            from: "usd".into(),
            to: "vnd".into(),
        })
        .await
        .unwrap();
        assert!(result.text.ends_with(" VND"));
        let translation = run(Lookup::Translate {
            text: "Thank you very much".into(),
            to_english: false,
        })
        .await
        .unwrap();
        assert_ne!(translation.text, "Thank you very much");
    });
}
