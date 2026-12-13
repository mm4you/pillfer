mod audio_output;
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

    let (fft_tx, fft_rx) = crossbeam_channel::unbounded();
    let (system_tx, system_rx) = crossbeam_channel::unbounded();
    let rt_handle = rt.handle().clone();

    media::spawn_media_worker(
        event_tx.clone(),
        media_rx,
        rt_handle,
    );
    audio::spawn_audio_workers(event_tx.clone(), audio_rx, fft_rx);
    system::spawn_system_watcher(event_tx.clone(), system_rx);
    clipboard::spawn_clipboard_watcher(event_tx.clone());
    agents::spawn_agent_workers(hook_port, event_tx.clone(), agent_rx);
    spawn_misc_worker(event_tx, misc_rx);

    // Command router owning the Tokio runtime alive
    std::thread::Builder::new()
        .name("pillfer-cmd-router".into())
        .spawn(move || {
            let _keep_rt_alive = rt;
            route_commands(cmd_rx, media_tx, audio_tx, agent_tx, misc_tx, fft_tx, system_tx);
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
    fft_tx: Sender<bool>,
    system_tx: Sender<ProviderActivity>,
) {
    while let Ok(cmd) = rx.recv() {
        match &cmd {
            IslandCommand::SetActivity(activity) => {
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
            | IslandCommand::SetMasterVolume(_)
            | IslandCommand::SetMicMuted(_)
            | IslandCommand::ToggleMic
            | IslandCommand::ToggleMasterMute
            | IslandCommand::SetAppVolume { .. } => {
                let _ = audio_tx.send(cmd);
            }
            IslandCommand::AnswerPermission { .. } => {
                let _ = agent_tx.send(cmd);
            }
            IslandCommand::SetBrightness(_)
            | IslandCommand::CopyImage(_)
            | IslandCommand::CopyText(_)
            | IslandCommand::CopyFiles(_)
            | IslandCommand::RunOcrRect { .. }
            | IslandCommand::SetStartup(_) => {
                let _ = misc_tx.send(cmd);
            }
        }
    }
}
