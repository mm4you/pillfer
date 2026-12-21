#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use island_core::{Config, IslandEvent};
use single_instance::SingleInstance;
use std::fs::{self, OpenOptions};
use std::sync::Mutex;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

fn claim_instance(name: &str, init: impl FnOnce()) -> Result<Option<SingleInstance>> {
    let instance = SingleInstance::new(name)?;
    if !instance.is_single() {
        return Ok(None);
    }
    init();
    Ok(Some(instance))
}

fn open_log(dir: &std::path::Path) -> std::io::Result<fs::File> {
    let _ = fs::create_dir_all(dir);
    let log_path = dir.join("pillfer.log");
    // Keep the previous session's stall diagnostics across restart. If the
    // previous log cannot be moved, append rather than losing the evidence.
    if log_path.is_file() {
        let _ = fs::rename(&log_path, dir.join("pillfer.previous.log"));
    }
    OpenOptions::new().create(true).append(true).open(log_path)
}

fn init_logging() {
    if let Ok(file) = open_log(&Config::app_dir()) {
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

    let Some(instance) = claim_instance("pillfer-single-instance", init_logging)? else {
        return Ok(());
    };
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
    let providers = island_providers::start_all_providers(&config, event_tx);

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

#[test]
fn duplicate_launch_preserves_current_and_previous_logs() -> Result<()> {
    use std::io::Write;
    const PROBE: &str = "PILLFER_TEST_DUPLICATE_TOKEN";
    if let Ok(token) = std::env::var(PROBE) {
        let token: u128 = token.parse()?;
        let name = format!("pillfer-test-{token}");
        let dir = std::env::temp_dir().join(&name);
        let instance = claim_instance(&name, || {
            open_log(&dir).unwrap().write_all(b"child").unwrap();
        })?;
        println!("claimed={}", instance.is_some());
        return Ok(());
    }
    let token = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
        * (1u128 << 32) + u128::from(std::process::id());
    let name = format!("pillfer-test-{token}");
    let probe = |expected: bool| -> Result<()> {
        // Launch the test harness, never the overlay or the user's actual mutex.
        let output = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "duplicate_launch_preserves_current_and_previous_logs", "--nocapture"])
            .env(PROBE, token.to_string())
            .output()?;
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains(&format!("claimed={expected}")), "{output:?}");
        Ok(())
    };
    let dir = std::env::temp_dir().join(&name);
    fs::create_dir(&dir)?;
    let current = dir.join("pillfer.log");
    let previous = dir.join("pillfer.previous.log");
    fs::write(&current, "previous")?;
    let log_start = || open_log(&dir).unwrap().write_all(b"current").unwrap();
    let first = claim_instance(&name, log_start)?.expect("first launch");
    assert!(claim_instance(&name, log_start)?.is_none());
    probe(false)?;
    assert_eq!(fs::read(&current)?, b"current");
    assert_eq!(fs::read(&previous)?, b"previous");
    drop(first);
    probe(true)?;
    assert_eq!(fs::read(&previous)?, b"current");
    assert_eq!(fs::read(&current)?, b"child");
    fs::remove_file(current)?;
    fs::remove_file(previous)?;
    fs::remove_dir(dir)?;
    Ok(())
}
