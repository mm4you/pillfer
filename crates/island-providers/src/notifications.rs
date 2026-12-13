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
        let (tx, events) = bounded(16);
        let (stop, stopped) = bounded(1);
        std::thread::Builder::new()
            .name("pillfer-notifications".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    let _ = tx.try_send(Update::Unavailable);
                    return;
                }
                let status = prompt.map_or(Ok(allowed), |op| op.join());
                if status.ok() == Some(Access::Allowed) && stopped.is_empty() {
                    if watch(&listener, &tx, &stopped, &allow, &mute).is_err() {
                        let _ = tx.try_send(Update::Unavailable);
                    }
                } else {
                    let _ = tx.try_send(Update::Denied);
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
        created_ticks: item.CreationTime()?.UniversalTime,
    }))
}

fn watch(
    listener: &Listener,
    tx: &Sender<Update>,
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
    let _ = tx.try_send(Update::Ready);
    let result = if token.is_some() {
        loop {
            crossbeam_channel::select! {
                recv(stop) -> _ => break Ok(()),
                recv(rx) -> change => {
                    let Ok((id, kind)) = change else { break Ok(()) };
                    if kind == UserNotificationChangedKind::Removed {
                        let _ = tx.try_send(Update::Removed(id));
                    } else if let Ok(item) = listener.GetNotification(id) {
                        if let Ok(Some(notice)) = decode(&item, allow, mute) {
                            let _ = tx.try_send(Update::Show(notice));
                        }
                    }
                }
                default(Duration::from_secs(10)) => {
                    if listener.GetAccessStatus().ok() != Some(Access::Allowed) {
                        let _ = tx.try_send(Update::Denied);
                        break Ok(());
                    }
                }
            }
        }
    } else {
        // Some desktop versions don't expose NotificationChanged. Never replay history.
        poll(listener, tx, stop, allow, mute)
    };
    if let Some(token) = token {
        let _ = listener.RemoveNotificationChanged(token);
    }
    result
}

fn poll(
    listener: &Listener,
    tx: &Sender<Update>,
    stop: &Receiver<()>,
    allow: &[String],
    mute: &[String],
) -> Result<()> {
    use std::collections::HashMap;
    let mut previous: Option<HashMap<u32, i64>> = None;
    loop {
        if listener.GetAccessStatus()? != Access::Allowed {
            let _ = tx.try_send(Update::Denied);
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
                let _ = tx.try_send(Update::Removed(*id));
            }
        }
        arrivals.sort_by_key(|n| n.created_ticks);
        for n in arrivals {
            let _ = tx.try_send(Update::Show(n));
        }
        previous = Some(current);
        if !matches!(stop.recv_timeout(Duration::from_secs(2)), Err(crossbeam_channel::RecvTimeoutError::Timeout)) {
            return Ok(());
        }
    }
}
