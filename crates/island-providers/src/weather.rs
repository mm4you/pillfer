use crossbeam_channel::Sender;
use island_core::{Config, IslandEvent};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use std::{collections::HashSet, io::Read, path::Path, time::Duration};

pub fn start(config: &Config, events: Sender<IslandEvent>, rt: &tokio::runtime::Handle) {
    if let Some([lat, lon]) = config.weather_coordinates
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
    {
        let tx = events.clone();
        rt.spawn(async move {
            let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(10)).build() else { return };
            let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code");
            loop {
                let current = fetch(&client, &url).await;
                if tx.send(IslandEvent::Weather(current)).is_err() { break; }
                tokio::time::sleep(Duration::from_secs(if current.is_some() { 1800 } else { 300 })).await;
            }
        });
    }
    if let Some(path) = config
        .calendar_file
        .clone()
        .filter(|path| path.is_absolute())
    {
        rt.spawn(async move {
            let mut announced = HashSet::new();
            loop {
                let file = path.clone();
                let now = Timestamp::now().as_second();
                announced.retain(|(_, start)| *start >= now);
                if let Ok(Ok(meetings)) =
                    tokio::task::spawn_blocking(move || read_calendar(&file, now)).await
                {
                    for meeting in meetings {
                        if !announced.insert((meeting.uid, meeting.time)) {
                            continue;
                        }
                        let event = IslandEvent::Meeting {
                            title: meeting.title,
                            url: meeting.url,
                            starts: Timestamp::from_second(meeting.time)
                                .unwrap()
                                .to_zoned(TimeZone::system())
                                .strftime("%H:%M")
                                .to_string(),
                        };
                        if events.send(event).is_err() {
                            return;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
    }
}

async fn fetch(client: &reqwest::Client, url: &str) -> Option<(i16, u8)> {
    let data: serde_json::Value = client
        .get(url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let current = data.get("current")?;
    Some((
        current.get("temperature_2m")?.as_f64()?.round() as i16,
        u8::try_from(current.get("weather_code")?.as_u64()?).ok()?,
    ))
}

#[derive(Default)]
struct Meeting {
    uid: String,
    title: String,
    time: i64,
    url: Option<String>,
}

fn read_calendar(path: &Path, now: i64) -> anyhow::Result<Vec<Meeting>> {
    let mut raw = String::new();
    const MAX: u64 = 4 * 1024 * 1024;
    std::fs::File::open(path)?
        .take(MAX + 1)
        .read_to_string(&mut raw)?;
    anyhow::ensure!(raw.len() <= MAX as usize, "Calendar exceeds 4 MiB");
    let unfolded = raw
        .replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "");
    let mut meetings = Vec::new();
    for block in unfolded.split("BEGIN:VEVENT\n").skip(1) {
        let Some((entry, _)) = block.split_once("END:VEVENT") else {
            continue;
        };
        let mut meeting = Meeting::default();
        let mut cancelled = false;
        for line in entry.lines().take_while(|s| !s.starts_with("BEGIN:")) {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            match key.split(';').next().unwrap_or("") {
                "UID" => meeting.uid = value.into(),
                "SUMMARY" => meeting.title = value.replace(r"\,", ","),
                "STATUS" => cancelled = value == "CANCELLED",
                "DTSTART" => meeting.time = start_time(key, value).unwrap_or_default(),
                "URL" | "CONFERENCE" | "LOCATION" | "DESCRIPTION" => {
                    if let Some(link) = value.split_whitespace().find(|s| s.starts_with("https://"))
                        && let Ok(url) = reqwest::Url::parse(link)
                        && url.host_str().is_some()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && (meeting.url.is_none() || key == "CONFERENCE")
                    {
                        meeting.url = Some(url.into());
                    }
                }
                _ => {}
            }
        }
        if !cancelled && (1..=900).contains(&(meeting.time - now)) {
            if meeting.uid.is_empty() {
                meeting.uid.clone_from(&meeting.title);
            }
            meetings.push(meeting);
        }
    }
    meetings.sort_by_key(|m| m.time);
    Ok(meetings)
}

fn start_time(key: &str, value: &str) -> Option<i64> {
    let local = DateTime::strptime("%Y%m%dT%H%M%S", value.trim_end_matches('Z')).ok()?;
    let zone = if value.ends_with('Z') {
        TimeZone::UTC
    } else if let Some(name) = key.split(';').find_map(|s| s.strip_prefix("TZID=")) {
        TimeZone::get(name.trim_matches('"')).ok()?
    } else {
        TimeZone::system()
    };
    Some(local.to_zoned(zone).ok()?.timestamp().as_second())
}

#[tokio::test]
#[ignore = "requests public sample coordinates from Open-Meteo"]
async fn weather_live_sample() {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let url = "https://api.open-meteo.com/v1/forecast?latitude=52.52&longitude=13.41&current=temperature_2m,weather_code";
    let (temperature, code) = fetch(&client, url).await.expect("current weather");
    assert!((-100..=70).contains(&temperature) && code <= 99);
}

#[test]
fn calendar_respects_window_unfolding_timezone_and_cancellation() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sample.ics");
    let time = start_time("DTSTART", "20261221T030000Z").unwrap();
    assert_eq!(
        start_time("DTSTART;TZID=Asia/Ho_Chi_Minh", "20261221T100000"),
        Some(time)
    );
    let event = "BEGIN:VEVENT\r\nDTSTART:20261221T030000Z\r\nSUMMARY:Design\r\n  review\r\nURL:https://example.org/join\r\nEND:VEVENT";
    std::fs::write(&path, event)?;
    assert!(read_calendar(&path, time - 901)?.is_empty());
    let events = read_calendar(&path, time - 900)?;
    assert_eq!(events[0].title, "Design review");
    assert_eq!(events[0].url.as_deref(), Some("https://example.org/join"));
    assert!(read_calendar(&path, time)?.is_empty());
    std::fs::write(
        &path,
        event.replace("SUMMARY:", "STATUS:CANCELLED\r\nSUMMARY:"),
    )?;
    assert!(read_calendar(&path, time - 20)?.is_empty());
    Ok(())
}
