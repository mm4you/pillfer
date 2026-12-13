pub mod agents;
pub mod audio;
pub mod lyrics;
pub mod media;
pub mod system;

use crossbeam_channel::{Receiver, Sender};
use island_core::{IslandCommand, IslandEvent};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub struct ProviderHandles {
    pub cmd_tx: Sender<IslandCommand>,
}

pub fn start_all_providers(hook_port: u16, event_tx: Sender<IslandEvent>) -> ProviderHandles {
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (media_tx, media_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (audio_tx, audio_rx) = crossbeam_channel::unbounded::<IslandCommand>();
    let (agent_tx, agent_rx) = crossbeam_channel::unbounded::<IslandCommand>();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Failed to build Tokio runtime for providers");

    let is_playing = Arc::new(AtomicBool::new(false));
    let rt_handle = rt.handle().clone();

    media::spawn_media_worker(event_tx.clone(), media_rx, rt_handle, Arc::clone(&is_playing));
    audio::spawn_audio_workers(event_tx.clone(), audio_rx, is_playing);
    system::spawn_system_watcher(event_tx.clone());
    agents::spawn_agent_workers(hook_port, event_tx, agent_rx);

    // Command router owning the Tokio runtime alive
    std::thread::Builder::new()
        .name("aether-cmd-router".into())
        .spawn(move || {
            let _keep_rt_alive = rt;
            route_commands(cmd_rx, media_tx, audio_tx, agent_tx);
        })
        .ok();

    ProviderHandles { cmd_tx }
}

fn route_commands(
    rx: Receiver<IslandCommand>,
    media_tx: Sender<IslandCommand>,
    audio_tx: Sender<IslandCommand>,
    agent_tx: Sender<IslandCommand>,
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
        }
    }
}
