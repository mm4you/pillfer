use crossbeam_channel::{Receiver, Sender, bounded};
use island_core::{
    Config,
    notification::{Notice, accepts},
};
use std::time::Duration;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    KnownNotificationBindings,
    Management::{
        UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
    },
    NotificationKinds, UserNotification, UserNotificationChangedEventArgs,
    UserNotificationChangedKind,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_core::Result;

pub enum Update {
    Ready,
    Denied,
    Unavailable,
    Show(Notice),
    Removed(u32),
}

// The worker is the only producer. Reserve one slot for terminal status so
// revocation always reaches the UI even during a burst of notifications.
const MAX_PENDING: usize = 16;
struct Updates(Sender<Update>);

impl Updates {
    fn send(&self, update: Update) {
        if matches!(update, Update::Denied | Update::Unavailable) || self.0.len() < MAX_PENDING {
            let _ = self.0.try_send(update);
        }
    }
}

pub struct Subscription {
    pub events: Receiver<Update>,
    stop: Sender<()>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

impl Subscription {
    // Windows requires RequestAccessAsync to originate from the UI thread.
    pub fn start(config: &Config, request: bool) -> anyhow::Result<Self> {
        let listener = Listener::Current()?;
        let allowed = listener.GetAccessStatus()?;
        let prompt = if request && allowed == Access::Unspecified {
            Some(listener.RequestAccessAsync()?)
        } else {
            None
        };
        let allow = config.notification_allow.clone();
        let mute = config.notification_mute.clone();
        let (tx, events) = bounded(MAX_PENDING + 1);
        let tx = Updates(tx);
        let (stop, stopped) = bounded(1);
        std::thread::Builder::new()
            .name("pillfer-notifications".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    tx.send(Update::Unavailable);
                    return;
                }
                let status = prompt.map_or(Ok(allowed), |op| op.join());
                if status.ok() == Some(Access::Allowed) && stopped.is_empty() {
                    if watch(&listener, &tx, &stopped, &allow, &mute).is_err() {
                        tx.send(Update::Unavailable);
                    }
                } else {
                    tx.send(Update::Denied);
                }
                unsafe {
                    CoUninitialize();
                }
            })?;
        Ok(Self { events, stop })
    }
}

fn decode(item: &UserNotification, allow: &[String], mute: &[String]) -> Result<Option<Notice>> {
    let info = item.AppInfo()?;
    let app_id = info.AppUserModelId()?.to_string();
    let app = info.DisplayInfo()?.DisplayName()?.to_string();
    if !accepts(allow, mute, &app, &app_id) {
        return Ok(None);
    }
    let visual = item.Notification()?.Visual()?;
    let binding = visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let parts = binding.GetTextElements()?;
    let mut lines = Vec::new();
    for i in 0..parts.Size()?.min(4) {
        let raw = parts.GetAt(i)?.Text()?.to_string();
        let line: String = raw.chars().take(256).collect();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        return Ok(None);
    }
    Ok(Some(Notice {
        id: item.Id()?,
        app,
        app_id,
        title: lines.remove(0),
        body: lines.join(" · "),
        meeting_url: None,
        created_ticks: item.CreationTime()?.UniversalTime,
        update: None,
    }))
}

fn watch(
    listener: &Listener,
    tx: &Updates,
    stop: &Receiver<()>,
    allow: &[String],
    mute: &[String],
) -> Result<()> {
    let (changes, rx) = bounded(64);
    let handler =
        TypedEventHandler::<Listener, UserNotificationChangedEventArgs>::new(move |_, event| {
            if let Some(event) = event.as_ref() {
                let _ = changes.try_send((event.UserNotificationId()?, event.ChangeKind()?));
            }
            Ok(())
        });
    let token = listener.NotificationChanged(&handler).ok();
    tx.send(Update::Ready);
    let result = if token.is_some() {
        let checks = crossbeam_channel::tick(Duration::from_secs(10));
        watch_events(stop, &checks, &rx, tx,
            || listener.GetAccessStatus().ok() == Some(Access::Allowed),
            |id| listener.GetNotification(id).ok()
                .and_then(|item| decode(&item, allow, mute).ok().flatten()));
        Ok(())
    } else {
        // Some desktop versions don't expose NotificationChanged. Never replay history.
        poll(listener, tx, stop, allow, mute)
    };
    if let Some(token) = token {
        let _ = listener.RemoveNotificationChanged(token);
    }
    result
}

fn watch_events(
    stop: &Receiver<()>,
    checks: &Receiver<std::time::Instant>,
    changes: &Receiver<(u32, UserNotificationChangedKind)>,
    tx: &Updates,
    permitted: impl Fn() -> bool,
    read: impl Fn(u32) -> Option<Notice>,
) {
    loop {
        // Unlike an inactivity timeout, a periodic tick can't be postponed by arrivals.
        crossbeam_channel::select_biased! {
            recv(stop) -> _ => return,
            recv(checks) -> check => {
                if check.is_err() || !permitted() {
                    tx.send(Update::Denied);
                    return;
                }
            }
            recv(changes) -> change => {
                let Ok((id, kind)) = change else {
                    tx.send(Update::Unavailable);
                    return;
                };
                if kind == UserNotificationChangedKind::Removed {
                    tx.send(Update::Removed(id));
                } else if let Some(notice) = read(id) {
                    tx.send(Update::Show(notice));
                }
            }
        }
    }
}

fn poll(
    listener: &Listener,
    tx: &Updates,
    stop: &Receiver<()>,
    allow: &[String],
    mute: &[String],
) -> Result<()> {
    use std::collections::HashMap;
    let mut previous: Option<HashMap<u32, i64>> = None;
    loop {
        if listener.GetAccessStatus()? != Access::Allowed {
            tx.send(Update::Denied);
            return Ok(());
        }
        let items = listener
            .GetNotificationsAsync(NotificationKinds::Toast)?
            .join()?;
        let mut current = HashMap::new();
        let mut arrivals = Vec::new();
        for i in 0..items.Size()? {
            let Ok(item) = items.GetAt(i) else { continue };
            let (Ok(id), Ok(created)) = (item.Id(), item.CreationTime()) else {
                continue;
            };
            current.insert(id, created.UniversalTime);
            if previous
                .as_ref()
                .is_some_and(|seen| seen.get(&id) != Some(&created.UniversalTime))
            {
                if let Ok(Some(notice)) = decode(&item, allow, mute) {
                    arrivals.push(notice);
                }
            }
        }
        if let Some(old) = previous {
            for id in old.keys().filter(|key| !current.contains_key(key)) {
                tx.send(Update::Removed(*id));
            }
        }
        arrivals.sort_by_key(|n| n.created_ticks);
        for n in arrivals {
            tx.send(Update::Show(n));
        }
        previous = Some(current);
        if !matches!(stop.recv_timeout(Duration::from_secs(2)), Err(crossbeam_channel::RecvTimeoutError::Timeout)) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revocation_precedes_pending_reads_and_survives_a_full_queue() {
        let (_stop_tx, stop) = bounded(1);
        let (ticks, checks) = bounded(1);
        let (pending, changes) = bounded(1);
        let (tx, events) = bounded(MAX_PENDING + 1);
        let updates = Updates(tx);
        for id in 0..128 {
            updates.send(Update::Removed(id));
        }
        ticks.send(std::time::Instant::now()).unwrap();
        pending.send((42, UserNotificationChangedKind::Added)).unwrap();
        watch_events(&stop, &checks, &changes, &updates, || false, |_| panic!("read after revocation"));
        assert_eq!(changes.len(), 1);
        assert_eq!(events.len(), 17);
        assert!(matches!(events.try_iter().last(), Some(Update::Denied)));
    }

    #[test]
    fn disabling_notifications_stops_before_reading_queued_items() {
        let (cancel, stop) = bounded(1);
        let (pending, changes) = bounded(1);
        let (tx, events) = bounded(MAX_PENDING + 1);
        cancel.send(()).unwrap();
        pending.send((42, UserNotificationChangedKind::Added)).unwrap();
        watch_events(&stop, &crossbeam_channel::never(), &changes, &Updates(tx),
            || true, |_| panic!("read after disabling notifications"));
        assert!(events.is_empty());
    }
}
