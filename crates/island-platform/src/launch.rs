//! Shell extensions and notification activation may wait for another process.
//! Keep those calls off the window thread and never queue launches behind a hang.
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use std::path::PathBuf;
use windows::Win32::{
    System::{
        Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance},
        Ole::{OleInitialize, OleUninitialize},
    },
    UI::{
        Shell::{
            AO_NONE, ApplicationActivationManager, IApplicationActivationManager, ShellExecuteW,
        },
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};
use windows_core::{HSTRING, w};

const MAX_ACTIVE: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Open(String),
    Photo(PathBuf),
    Folder(PathBuf),
    Notification { app: String, id: String },
}

impl Target {
    fn activate(&self) -> bool {
        let file = match self {
            Self::Open(value) => HSTRING::from(value.as_str()),
            Self::Folder(path) if !path.is_dir() => return false,
            Self::Photo(path) | Self::Folder(path) => HSTRING::from(path.as_os_str()),
            Self::Notification { id, .. } => unsafe {
                let manager: windows_core::Result<IApplicationActivationManager> =
                    CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER);
                return manager
                    .and_then(|manager| {
                        manager.ActivateApplication(&HSTRING::from(id.as_str()), None, AO_NONE)
                    })
                    .is_ok();
            },
        };
        unsafe { ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL).0 as isize > 32 }
    }
}

#[derive(Default)]
pub(crate) struct Launches {
    active: Vec<(Option<Target>, Receiver<bool>)>,
    rejected: Option<Target>,
}

impl Launches {
    pub fn open(&mut self, value: impl Into<String>) {
        self.start(Target::Open(value.into()));
    }

    pub fn start(&mut self, target: Target) {
        self.dispatch(target, Target::activate);
    }

    fn dispatch(&mut self, target: Target, run: impl FnOnce(&Target) -> bool + Send + 'static) {
        if self
            .active
            .iter()
            .any(|(key, _)| key.as_ref() == Some(&target))
        {
            return;
        }
        if self.active.len() >= MAX_ACTIVE {
            self.rejected = Some(target);
            return;
        }
        let (tx, rx) = bounded(1);
        let job = target.clone();
        let started = std::thread::Builder::new()
            .name("pillfer-open".into())
            .spawn(move || {
                if unsafe { OleInitialize(None) }.is_err() {
                    return;
                }
                let ok = run(&job);
                unsafe {
                    OleUninitialize();
                }
                let _ = tx.send(ok);
            });
        if started.is_ok() {
            self.active.push((Some(target), rx));
        } else {
            self.rejected = Some(target);
        }
    }

    // Keep accounting for in-flight workers but suppress obsolete feedback.
    pub fn forget(&mut self, matches: impl Fn(&Target) -> bool) {
        for (target, _) in &mut self.active {
            if target.as_ref().is_some_and(&matches) {
                *target = None;
            }
        }
        if self.rejected.as_ref().is_some_and(matches) {
            self.rejected = None;
        }
    }

    pub fn poll(&mut self, mut report: impl FnMut(&Target, bool)) {
        if let Some(target) = self.rejected.take() {
            report(&target, false);
        }
        self.active.retain(|(key, rx)| {
            let ok = match rx.try_recv() {
                Ok(ok) => ok,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => false,
            };
            if let Some(target) = key {
                report(target, ok);
            }
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn opening_a_removed_folder_does_not_invoke_the_file_handler() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(file.is_file());
        assert!(!Target::Folder(file).activate());
    }

    #[test]
    fn blocked_shell_is_bounded_and_does_not_delay_other_results() {
        let mut pending = Launches::default();
        let (release, wait) = bounded(MAX_ACTIVE);
        for n in 0..MAX_ACTIVE - 1 {
            let wait = wait.clone();
            let target = Target::Photo(format!("{n}.png").into());
            pending.dispatch(target.clone(), move |_| {
                wait.recv_timeout(Duration::from_secs(5)).is_ok()
            });
            pending.dispatch(target, |_| false);
        }
        assert_eq!(pending.active.len(), MAX_ACTIVE - 1);
        let fast = Target::Open("sample".into());
        pending.dispatch(fast.clone(), |_| true);
        let overflow = Target::Open("overflow".into());
        pending.dispatch(overflow.clone(), |_| true);
        assert_eq!(pending.active.len(), MAX_ACTIVE);
        let mut ready = crossbeam_channel::Select::new();
        ready.recv(&pending.active[MAX_ACTIVE - 1].1);
        ready.ready_timeout(Duration::from_secs(3)).unwrap();
        drop(ready);
        let mut results = Vec::new();
        pending.poll(|target, ok| results.push((target.clone(), ok)));
        assert_eq!(results, [(overflow, false), (fast, true)]);
        pending.forget(|t| matches!(t, Target::Photo(_)));
        for _ in 0..MAX_ACTIVE - 1 {
            release.send(()).unwrap();
        }
        for (_, rx) in &pending.active {
            assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        }
        pending.poll(|_, _| panic!("stale result"));
        assert!(pending.active.is_empty());
    }
}
