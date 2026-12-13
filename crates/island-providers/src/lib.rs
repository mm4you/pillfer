pub mod agents;
pub mod audio;
pub mod brightness;
pub mod clipboard;
pub mod lyrics;
pub mod media;
pub mod ocr;
pub mod system;

use crossbeam_channel::{Receiver, Sender};
use island_core::{IslandCommand, IslandEvent};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub struct ProviderHandles {
    pub cmd_tx: Sender<IslandCommand>,
}

pub fn start_all_providers(hook_port: u16, event_tx: Sender<IslandEvent>) -> ProviderHandles {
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

    let is_playing = Arc::new(AtomicBool::new(false));
    let rt_handle = rt.handle().clone();

    media::spawn_media_worker(
        event_tx.clone(),
        media_rx,
        rt_handle,
        Arc::clone(&is_playing),
    );
    audio::spawn_audio_workers(event_tx.clone(), audio_rx, is_playing);
    system::spawn_system_watcher(event_tx.clone());
    clipboard::spawn_clipboard_watcher(event_tx.clone());
    agents::spawn_agent_workers(hook_port, event_tx.clone(), agent_rx);
    spawn_misc_worker(event_tx, misc_rx);

    // Command router owning the Tokio runtime alive
    std::thread::Builder::new()
        .name("pillfer-cmd-router".into())
        .spawn(move || {
            let _keep_rt_alive = rt;
            route_commands(cmd_rx, media_tx, audio_tx, agent_tx, misc_tx);
        })
        .ok();

    ProviderHandles { cmd_tx }
}

fn spawn_misc_worker(event_tx: Sender<IslandEvent>, rx: Receiver<IslandCommand>) {
    std::thread::Builder::new()
        .name("pillfer-misc-cmd".into())
        .spawn(move || {
            let init_b = brightness::query_brightness();
            let _ = event_tx.send(IslandEvent::BrightnessUpdated(init_b));
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    IslandCommand::SetBrightness(lvl) => {
                        let st = brightness::set_brightness(lvl);
                        let _ = event_tx.send(IslandEvent::BrightnessUpdated(st));
                    }
                    IslandCommand::CopyText(text) => {
                        if let Err(e) = clipboard::write_clipboard_text(&text) {
                            tracing::warn!("CopyText failed: {e}");
                        }
                    }
                    IslandCommand::CopyFiles(paths) => {
                        let count = paths.len();
                        if let Err(e) = clipboard::write_clipboard_files(&paths) {
                            tracing::warn!("CopyFiles failed: {e}");
                        } else {
                            let _ = event_tx.send(IslandEvent::Toast {
                                title: "Copied File".into(),
                                body: format!("{count} item(s) ready to paste"),
                            });
                        }
                    }
                    IslandCommand::RunOcrRect { x, y, w, h } => {
                        ocr::spawn_region_ocr(x, y, w, h, event_tx.clone());
                    }
                    IslandCommand::SetStartup(enabled) => {
                        if let Err(e) = system::set_run_at_startup(enabled) {
                            tracing::warn!("SetStartup failed: {e}");
                        }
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
) {
    while let Ok(cmd) = rx.recv() {
        match &cmd {
            IslandCommand::MediaToggle
            | IslandCommand::MediaNext
            | IslandCommand::MediaPrev
            | IslandCommand::MediaSeekMs(_) => {
                let _ = media_tx.send(cmd);
            }
            IslandCommand::SetMasterVolume(_)
            | IslandCommand::ToggleMasterMute
            | IslandCommand::SetAppVolume { .. } => {
                let _ = audio_tx.send(cmd);
            }
            IslandCommand::AnswerPermission { .. } => {
                let _ = agent_tx.send(cmd);
            }
            IslandCommand::SetBrightness(_)
            | IslandCommand::CopyText(_)
            | IslandCommand::CopyFiles(_)
            | IslandCommand::RunOcrRect { .. }
            | IslandCommand::SetStartup(_) => {
                let _ = misc_tx.send(cmd);
            }
        }
    }
}
