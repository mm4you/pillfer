pub mod hardware;
pub mod booth;
mod audio_output;
mod lookup;
mod snapshots;
pub mod share;
mod weather;
mod shelf_image;
mod shelf_zip;
pub use snapshots::Snapshots;
pub mod agents;
pub mod audio;
pub mod brightness;
pub mod clipboard;
pub mod lyrics;
pub mod media;
pub mod notifications;
pub mod ocr;
pub mod system;

use crossbeam_channel::{Receiver, Sender};
use island_core::{IslandCommand, IslandEvent};
use island_core::ProviderActivity;

pub struct ProviderHandles {
    pub cmd_tx: Sender<IslandCommand>,
    pub snapshots: Snapshots,
    pub updates: updater::UpdateChecks,
}

pub fn start_all_providers(config: &island_core::Config, event_tx: Sender<IslandEvent>) -> ProviderHandles {
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (media_tx, media_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (audio_tx, audio_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (agent_tx, agent_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (misc_tx, misc_rx) = crossbeam_channel::unbounded::<IslandCommand>();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Failed to build Tokio runtime for providers");

    let (fft_tx, fft_rx) = crossbeam_channel::unbounded();
    let (system_tx, system_rx) = crossbeam_channel::unbounded();
    let rt_handle = rt.handle().clone();
    let updates = updater::UpdateChecks::start(&rt_handle);

    let (publisher, snapshots) = snapshots::channel(event_tx.clone());
    media::spawn_media_worker(
        publisher.clone(),
        media_rx,
        rt_handle,
    );
    audio::spawn_audio_workers(publisher.clone(), audio_rx, fft_rx);
    system::spawn_system_watcher(event_tx.clone(), system_rx);
    clipboard::spawn_clipboard_watcher(publisher);
    weather::start(config, event_tx.clone(), rt.handle());
    if config.agent_enabled {
        agents::spawn_agent_workers(config.hook_port, event_tx.clone(), agent_rx);
    }
    spawn_misc_worker(event_tx, misc_rx, rt.handle().clone());

    // Command router owning the Tokio runtime alive
    std::thread::Builder::new()
        .name("pillfer-cmd-router".into())
        .spawn(move || {
            let _keep_rt_alive = rt;
            route_commands(cmd_rx, media_tx, audio_tx, agent_tx, misc_tx, fft_tx, system_tx);
        })
        .ok();

    ProviderHandles { cmd_tx, snapshots, updates }
}

fn spawn_misc_worker(event_tx: Sender<IslandEvent>, rx: Receiver<IslandCommand>, rt: tokio::runtime::Handle) {
    std::thread::Builder::new()
        .name("pillfer-misc-cmd".into())
        .spawn(move || {
            let levels = brightness::start(&rt, event_tx.clone());
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    IslandCommand::Lookup(id, request) => {
                        let tx = event_tx.clone();
                        rt.spawn(async move {
                            let _ = tx.send(IslandEvent::LookupResult(id, lookup::run(request).await));
                        });
                    }
                    IslandCommand::SetActivity(ProviderActivity::Mixer) => {
                        // Refresh on entry without replacing an outstanding drag target.
                        levels.send_modify(|_| {});
                    }
                    IslandCommand::SetBrightness(revision, lvl) => {
                        levels.send_modify(|value| {
                            value.0 = revision;
                            value.1 = lvl;
                        });
                    }
                    IslandCommand::RefreshBrightness(ticket) => {
                        levels.send_modify(|value| value.2 = ticket);
                    }
                    IslandCommand::CopyPhoto(photo, reply) => {
                        use island_core::booth::{FileAction, PhotoCopy};
                        let result = match photo {
                            PhotoCopy::Image(frame) => FileAction::from(clipboard::write_camera_photo(&frame).is_ok()),
                            PhotoCopy::File(photo) => booth::with_saved_photo(&photo, || {
                                clipboard::write_clipboard_files(&[photo.path.to_string_lossy().into_owned()]).is_ok()
                            }),
                        };
                        let _ = reply.try_send(result);
                    }
                    IslandCommand::CopyImage(image) => {
                        let result = clipboard::write_clipboard_image(&image);
                        let _ = event_tx.send(IslandEvent::ClipboardWritten(result.is_ok()));
                    }
                    IslandCommand::CopyText(text) => {
                        let result = clipboard::write_clipboard_text(&text);
                        let _ = event_tx.send(IslandEvent::ClipboardWritten(result.is_ok()));
                    }
                    IslandCommand::CopyFiles(paths) => {
                        let result = clipboard::write_clipboard_files(&paths);
                        let _ = event_tx.send(IslandEvent::ClipboardWritten(result.is_ok()));
                    }
                    IslandCommand::ExportImage(path, action) => {
                        let tx = event_tx.clone();
                        rt.spawn_blocking(move || {
                            let result = shelf_image::export(std::path::Path::new(&path), action)
                                .map_err(|_| ());
                            let _ = tx.send(IslandEvent::ImageExported(result));
                        });
                    }
                    IslandCommand::ZipShelfFiles(paths) => {
                        let tx = event_tx.clone();
                        rt.spawn_blocking(move || {
                            let result = shelf_zip::archive(paths).map_err(|error| {
                                tracing::warn!("Could not create shelf archive: {error:#}");
                            });
                            let _ = tx.send(IslandEvent::ShelfArchiveFinished(result));
                        });
                    }
                    IslandCommand::RunOcrRect { x, y, w, h } => {
                        ocr::spawn_region_ocr(x, y, w, h, event_tx.clone());
                    }
                    IslandCommand::SetStartup(enabled) => {
                        let result = system::set_run_at_startup(enabled)
                            .map(|_| enabled)
                            .map_err(|err| tracing::warn!("SetStartup failed: {err}"));
                        let _ = event_tx.send(IslandEvent::StartupChanged(result));
                    }
                    _ => {}
                }
            }
        })
        .ok();
}

fn route_commands(
    rx: Receiver<IslandCommand>,
    media_tx: Sender<IslandCommand>,
    audio_tx: Sender<IslandCommand>,
    agent_tx: Sender<IslandCommand>,
    misc_tx: Sender<IslandCommand>,
    fft_tx: Sender<bool>,
    system_tx: Sender<ProviderActivity>,
) {
    while let Ok(cmd) = rx.recv() {
        match &cmd {
            IslandCommand::SetActivity(activity) => {
                if *activity == ProviderActivity::Mixer {
                    let _ = misc_tx.send(cmd.clone());
                }
                let _ = fft_tx.send(*activity == ProviderActivity::Spectrum);
                let _ = system_tx.send(*activity);
                let _ = audio_tx.send(cmd);
            }
            IslandCommand::MediaToggle
            | IslandCommand::MediaNext
            | IslandCommand::MediaPrev
            | IslandCommand::MediaSeekMs(_) => {
                let _ = media_tx.send(cmd);
            }
            IslandCommand::SetAudioOutput(_)
            | IslandCommand::SetMasterVolume { .. }
            | IslandCommand::SetMicMuted(_)
            | IslandCommand::ToggleMic
            | IslandCommand::ToggleMasterMute { .. }
            | IslandCommand::SetAppMute { .. }
            | IslandCommand::SetAppVolume { .. } => {
                let _ = audio_tx.send(cmd);
            }
            IslandCommand::AnswerPermission { .. } => {
                let _ = agent_tx.send(cmd);
            }
            IslandCommand::RefreshBrightness(_) | IslandCommand::SetBrightness(..)
            | IslandCommand::CopyImage(_)
            | IslandCommand::CopyPhoto(..)
            | IslandCommand::Lookup(_, _)
            | IslandCommand::CopyText(_)
            | IslandCommand::CopyFiles(_)
            | IslandCommand::ExportImage(_, _)
            | IslandCommand::ZipShelfFiles(_)
            | IslandCommand::RunOcrRect { .. }
            | IslandCommand::SetStartup(_) => {
                let _ = misc_tx.send(cmd);
            }
        }
    }
}

pub mod updater;
