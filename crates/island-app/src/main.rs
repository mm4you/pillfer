#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use island_core::{Config, IslandEvent};
use single_instance::SingleInstance;
use std::fs::{self, OpenOptions};
use std::sync::Mutex;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

fn init_logging() {
    let dir = Config::app_dir();
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("pillfer.log");
    // Keep the previous session's stall diagnostics across restart. If the
    // previous log cannot be moved, append rather than losing the evidence.
    if log_path.is_file() {
        let _ = fs::rename(&log_path, dir.join("pillfer.previous.log"));
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = tracing_subscriber::fmt()
            .with_writer(Mutex::new(file))
            .with_ansi(false)
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt().try_init();
    }
}

fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let instance = SingleInstance::new("pillfer-single-instance")?;
    if !instance.is_single() {
        return Ok(());
    }

    // A second launch must not truncate the running instance’s diagnostics.
    init_logging();
    tracing::info!("Starting Pillfer v{}", env!("CARGO_PKG_VERSION"));
    if let Err(error) = island_providers::updater::cleanup_previous_update() {
        tracing::warn!("Could not remove a confirmed update backup: {error:#}");
    }
    let config = Config::load();
    if config.download_updates_in_background {
        match island_providers::updater::apply_pending_update(config.skipped_update.as_deref()) {
            Ok(Some(update)) => {
                drop(instance);
                return update.restart();
            }
            Ok(None) => {}
            Err(error) => tracing::warn!("Could not apply staged update: {error:#}"),
        }
    }
    let (event_tx, event_rx) = crossbeam_channel::unbounded::<IslandEvent>();
    let providers = island_providers::start_all_providers(config.hook_port, event_tx);

    let update = island_platform::run_island_loop(
        config, event_rx, providers.cmd_tx, providers.snapshots, providers.updates,
    )?;
    drop(instance);
    if let Some(update) = update {
        if let Err(error) = update.restart() {
            tracing::error!("Update restart failed: {error:#}");
            return Err(error);
        }
    }
    Ok(())
}
