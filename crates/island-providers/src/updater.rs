use anyhow::{Context, Result, ensure};
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const API: &str = "https://api.github.com/repos/mm4you/pillfer/releases";
const PAGE: &str = "https://github.com/mm4you/pillfer/releases";
const SETUP: &str = "pillfer-setup-x64.exe";
const EXE: &str = "pillfer-win-x64.exe";
const SUMS: &str = "SHA256SUMS.txt";
const MAX_UPDATE_BYTES: usize = 128 * 1024 * 1024;

pub const RELEASES_PAGE: &str = PAGE;

pub struct InstalledUpdate {
    exe: PathBuf,
    backup: PathBuf,
}

const UPDATE_ATTEMPT: &str = "PILLFER_UPDATE_ATTEMPT";

impl InstalledUpdate {
    pub fn restart(self) -> Result<()> {
        let seed = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let attempt = format!("{}-{seed}", std::process::id());
        let ready = ready_path(&self.exe, &attempt);
        let child = Command::new(&self.exe)
            .env(UPDATE_ATTEMPT, &attempt)
            .spawn();
        self.finish_restart(child, &ready, Duration::from_secs(15))
    }

    fn finish_restart(
        self,
        child: std::io::Result<Child>,
        ready: &Path,
        deadline: Duration,
    ) -> Result<()> {
        let mut child = match child {
            Ok(child) => child,
            Err(error) => return self.restore(error.into()),
        };
        let start = Instant::now();
        loop {
            if ready.is_file() {
                self.confirm_restart(ready);
                return Ok(());
            }
            if let Some(status) = child.try_wait()? {
                // The child may have acknowledged immediately before exiting.
                if ready.is_file() {
                    self.confirm_restart(ready);
                    return Ok(());
                }
                return self.restore(anyhow::anyhow!(
                    "Updated Pillfer exited before drawing ({status})"
                ));
            }
            if start.elapsed() >= deadline {
                tracing::warn!(
                    "Updated Pillfer has not drawn yet; retaining backup at {}",
                    self.backup.display()
                );
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn confirm_restart(&self, ready: &Path) {
        let result = (|| -> Result<()> {
            let previous = Version::parse(env!("CARGO_PKG_VERSION"))?;
            let current = Version::parse(&read_version_file(ready)?)?;
            write_confirmation(&self.exe, &previous, &current)
        })();
        if let Err(error) = result {
            tracing::warn!("Could not record successful update for backup cleanup: {error:#}");
        }
        let _ = fs::remove_file(ready);
    }

    fn restore(self, error: anyhow::Error) -> Result<()> {
        fs::rename(&self.backup, &self.exe).with_context(|| {
            format!(
                "Restart failed ({error}); previous binary: {}",
                self.backup.display()
            )
        })?;
        Err(error).context("Restart failed; restored the previous executable")
    }
}

fn ready_path(exe: &Path, attempt: &str) -> PathBuf {
    exe.with_extension(format!("exe.{attempt}.ready"))
}

fn read_version_file(path: &Path) -> Result<String> {
    let mut contents = String::new();
    fs::File::open(path)?
        .take(257)
        .read_to_string(&mut contents)?;
    ensure!(contents.len() <= 256, "Update confirmation is too long");
    Ok(contents)
}

fn confirmation_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.update-confirmed")
}

fn backup_path(exe: &Path, version: &Version) -> PathBuf {
    exe.with_extension(format!("exe.{version}.old"))
}

fn write_confirmation(exe: &Path, previous: &Version, current: &Version) -> Result<()> {
    ensure!(
        previous < current && previous.build.is_empty() && current.build.is_empty(),
        "Invalid version pair in update confirmation"
    );
    fs::write(confirmation_path(exe), format!("{previous} {current}"))?;
    Ok(())
}

pub fn cleanup_previous_update() -> Result<()> {
    let exe = std::env::current_exe()?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    cleanup_confirmed(&exe, &current)
}

fn cleanup_confirmed(exe: &Path, current: &Version) -> Result<()> {
    let receipt = confirmation_path(exe);
    if !receipt.try_exists()? {
        return Ok(());
    }
    let record = read_version_file(&receipt)?;
    let (from, to) = record
        .split_once(' ')
        .context("Malformed update confirmation")?;
    let previous = Version::parse(from)?;
    let checked = Version::parse(to)?;
    if checked != *current {
        return Ok(());
    }
    ensure!(
        previous < checked && previous.build.is_empty() && checked.build.is_empty(),
        "Invalid version pair in update confirmation"
    );
    match fs::remove_file(backup_path(exe, &previous)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    fs::remove_file(receipt)?;
    Ok(())
}

pub fn acknowledge_update_startup() {
    let Ok(attempt) = std::env::var(UPDATE_ATTEMPT) else {
        return;
    };
    let Some((parent, stamp)) = attempt.split_once('-') else {
        return;
    };
    if parent.parse::<u32>().is_err() || stamp.parse::<u128>().is_err() {
        return;
    }
    let result = (|| -> Result<()> {
        let exe = std::env::current_exe()?;
        let ready = ready_path(&exe, &attempt);
        let temporary = exe.with_extension(format!("exe.{attempt}.ready-tmp"));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        let written = file.write_all(env!("CARGO_PKG_VERSION").as_bytes());
        drop(file);
        let result = written.and_then(|()| fs::rename(&temporary, ready));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result?;
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!("Could not acknowledge update startup: {error:#}");
    }
}

fn replace_executable(exe: &Path, bytes: &[u8]) -> Result<InstalledUpdate> {
    let backup = backup_path(exe, &Version::parse(env!("CARGO_PKG_VERSION"))?);
    let staged = exe.with_extension(format!("exe.{}.update", std::process::id()));
    ensure!(
        !backup.try_exists()?,
        "Previous update backup already exists"
    );
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)?;
    let write = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = write
        .and_then(|()| fs::rename(exe, &backup))
        .map_err(anyhow::Error::from)
        .and_then(|()| {
            if let Err(error) = fs::rename(&staged, exe) {
                fs::rename(&backup, exe).with_context(|| {
                    format!(
                        "Could not install update ({error}); previous binary: {}",
                        backup.display()
                    )
                })?;
                return Err(error)
                    .context("Could not install update; restored the previous executable");
            }
            Ok(InstalledUpdate {
                exe: exe.into(),
                backup,
            })
        });
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}

fn pending_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.pending-update")
}

fn save_pending(exe: &Path, tag: &str, bytes: &[u8]) -> Result<()> {
    let path = pending_path(exe);
    let temporary = exe.with_extension(format!("exe.{}.pending-tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    // Commit the version, checksum and executable together with one rename.
    let result = (|| -> Result<()> {
        writeln!(file, "{tag} {}", hex::encode(Sha256::digest(bytes)))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn apply_pending_update(skipped: Option<&str>) -> Result<Option<InstalledUpdate>> {
    let exe = std::env::current_exe()?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    apply_pending(&exe, &current, skipped)
}

fn apply_pending(
    exe: &Path,
    current: &Version,
    skipped: Option<&str>,
) -> Result<Option<InstalledUpdate>> {
    let path = pending_path(exe);
    let file = match fs::File::open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let mut package = Vec::new();
    file.take((MAX_UPDATE_BYTES + 257) as u64)
        .read_to_end(&mut package)?;
    ensure!(
        package.len() <= MAX_UPDATE_BYTES + 256,
        "Staged update is too large"
    );
    let mut parts = package.splitn(2, |&byte| byte == b'\n');
    let header = parts.next().unwrap_or_default();
    ensure!(header.len() <= 255, "Staged update header is too long");
    let (tag, digest) = std::str::from_utf8(header)?
        .split_once(' ')
        .context("Invalid staged update header")?;
    let target = Version::parse(tag.strip_prefix('v').context("Invalid staged update tag")?)?;
    if target <= *current
        || skipped == Some(tag)
        || (current.pre.is_empty() && !target.pre.is_empty())
    {
        return Ok(None);
    }
    ensure!(
        target.build.is_empty(),
        "Staged update tag contains build metadata"
    );
    let bytes = parts.next().context("Staged executable is missing")?;
    ensure!(
        bytes.starts_with(b"MZ") && bytes.len() <= MAX_UPDATE_BYTES,
        "Invalid staged executable"
    );
    let mut expected = [0; 32];
    hex::decode_to_slice(digest, &mut expected)?;
    verify(bytes, bytes.len(), expected)?;

    // Consume before installing. A launch failure restores the old EXE without
    // repeatedly retrying the same update each time that EXE is opened.
    fs::remove_file(&path)?;
    replace_executable(exe, bytes).map(Some)
}

pub enum UpdateAction {
    Portable(InstalledUpdate),
    Setup(tempfile::TempPath),
}

impl UpdateAction {
    pub fn restart(self) -> Result<()> {
        match self {
            Self::Portable(update) => update.restart(),
            Self::Setup(path) => {
                // Keep the verified package until the interactive installer exits.
                let status = Command::new(&path).status()?;
                ensure!(status.success(), "Installer exited with {status}");
                Ok(())
            }
        }
    }
}

pub struct UpdateInstall {
    progress: Arc<AtomicU8>,
    pub result: crossbeam_channel::Receiver<Result<UpdateAction>>,
}

impl UpdateInstall {
    pub fn percent(&self) -> u8 {
        self.progress.load(Ordering::Relaxed)
    }
}

pub struct UpdateChecks {
    requests: tokio::sync::mpsc::Sender<()>,
    runtime: tokio::runtime::Handle,
    pub results: crossbeam_channel::Receiver<(bool, Result<Option<Update>>)>,
}

impl UpdateChecks {
    pub(crate) fn start(rt: &tokio::runtime::Handle) -> Self {
        let (requests, mut incoming) = tokio::sync::mpsc::channel(1);
        let (outgoing, results) = crossbeam_channel::unbounded();
        rt.spawn(async move {
            // Delay the first request so startup graphics are ready.
            let mut scheduled = tokio::time::interval_at(
                tokio::time::Instant::now() + Duration::from_secs(5),
                Duration::from_secs(8 * 60 * 60),
            );
            scheduled.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let manual = tokio::select! {
                    _ = scheduled.tick() => false,
                    request = incoming.recv() => {
                        if request.is_none() { break; }
                        true
                    }
                };
                scheduled.reset();
                let result = check().await;
                let manual = manual || incoming.try_recv().is_ok();
                if outgoing.send((manual, result)).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            results,
            runtime: rt.clone(),
        }
    }

    pub fn check_now(&self) {
        let _ = self.requests.try_send(());
    }

    pub fn stage(&self, update: Update) -> crossbeam_channel::Receiver<Result<()>> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.runtime.spawn(async move {
            let result = async {
                let bytes = update.download_with(|_| {}).await?;
                ensure!(
                    bytes.starts_with(b"MZ"),
                    "Update is not a Windows executable"
                );
                let exe = std::env::current_exe()?;
                tokio::task::spawn_blocking(move || save_pending(&exe, &update.tag, &bytes)).await?
            }
            .await;
            let _ = tx.send(result);
        });
        rx
    }

    pub fn install(&self, update: Update) -> UpdateInstall {
        let (tx, result) = crossbeam_channel::bounded(1);
        let progress = Arc::new(AtomicU8::new(0));
        let report = progress.clone();
        self.runtime.spawn(async move {
            let result = match std::env::current_exe() {
                Ok(exe) => prepare_install(exe, &update, |percent| report.store(percent, Ordering::Relaxed)).await,
                Err(error) => Err(error.into()),
            };
            let _ = tx.send(result);
        });
        UpdateInstall { progress, result }
    }
}

async fn prepare_install(
    exe: PathBuf,
    update: &Update,
    progress: impl FnMut(u8),
) -> Result<UpdateAction> {
    let dir = exe.parent().context("Application folder missing")?;
    if let Err(error) = tempfile::tempfile_in(dir) {
        if error.kind() != std::io::ErrorKind::PermissionDenied {
            return Err(error.into());
        }
        let size = update.setup_size.context("Installer unavailable")?;
        let bytes = update.download_asset(SETUP, size, progress).await?;
        ensure!(bytes.starts_with(b"MZ"), "Invalid installer");
        let mut file = tempfile::Builder::new().prefix("pillfer-setup-").suffix(".exe").tempfile()?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        return Ok(UpdateAction::Setup(file.into_temp_path()));
    }

    let bytes = update.download_with(progress).await?;
    ensure!(bytes.starts_with(b"MZ"), "Update is not a Windows executable");
    tokio::task::spawn_blocking(move || replace_executable(&exe, &bytes))
        .await?
        .map(UpdateAction::Portable)
}

#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    pub notes: String,
    tag: String,
    size: usize,
    setup_size: Option<usize>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    state: String,
}

fn select(current: &Version, releases: Vec<Release>) -> Option<Update> {
    releases
        .into_iter()
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
            // Ignore tags containing metadata or characters outside the canonical version.
            if release.draft
                || version <= *current
                || !version.build.is_empty()
                || (current.pre.is_empty() && (release.prerelease || !version.pre.is_empty()))
            {
                return None;
            }
            let exe = release
                .assets
                .iter()
                .find(|a| a.name == EXE && a.state == "uploaded")?;
            let _ = release
                .assets
                .iter()
                .find(|a| a.name == SUMS && a.state == "uploaded")?;
            if exe.size == 0 || exe.size > MAX_UPDATE_BYTES {
                return None;
            }
            Some(Update {
                version,
                notes: release.body.unwrap_or_default(),
                tag: release.tag_name,
                size: exe.size,
                setup_size: release.assets.iter().find(|asset| asset.name == SETUP && asset.state == "uploaded"
                    && (1..=MAX_UPDATE_BYTES).contains(&asset.size)).map(|asset| asset.size),
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .user_agent(concat!("Pillfer/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(60))
        .build()?)
}

async fn read_limited(response: Response, limit: usize) -> Result<Vec<u8>> {
    read_with_progress(response, limit, |_| {}).await
}

async fn read_with_progress(
    mut response: Response,
    limit: usize,
    mut report: impl FnMut(usize),
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            chunk.len() <= limit - bytes.len(),
            "Update response exceeds the size limit"
        );
        bytes.extend_from_slice(&chunk);
        report(bytes.len());
    }
    Ok(bytes)
}

pub async fn check() -> Result<Option<Update>> {
    check_from(&Version::parse(env!("CARGO_PKG_VERSION"))?).await
}

async fn check_from(current: &Version) -> Result<Option<Update>> {
    let client = client()?;
    let url = if current.pre.is_empty() {
        format!("{API}/latest")
    } else {
        format!("{API}?per_page=20")
    };
    let response = client.get(url).send().await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND && current.pre.is_empty() {
        return Ok(None);
    }
    let bytes = read_limited(response.error_for_status()?, 4 * 1024 * 1024).await?;
    let releases = if current.pre.is_empty() {
        vec![serde_json::from_slice(&bytes)?]
    } else {
        serde_json::from_slice(&bytes)?
    };
    Ok(select(current, releases))
}

impl Update {
    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn page(&self) -> String {
        format!("{PAGE}/tag/{}", self.tag)
    }

    // The caller may stage these bytes only after all checks succeed.
    async fn download_with(&self, report: impl FnMut(u8)) -> Result<Vec<u8>> {
        self.download_asset(EXE, self.size, report).await
    }

    async fn download_asset(&self, name: &str, size: usize, mut report: impl FnMut(u8)) -> Result<Vec<u8>> {
        let client = client()?;
        let base = format!("{PAGE}/download/{}", self.tag);
        let sums = client
            .get(format!("{base}/{SUMS}"))
            .send()
            .await?
            .error_for_status()?;
        let sums = read_limited(sums, 32 * 1024).await?;
        let expected = asset_hash(std::str::from_utf8(&sums)?, name)?;
        let exe = client
            .get(format!("{base}/{name}"))
            .send()
            .await?
            .error_for_status()?;
        let exe = read_with_progress(exe, size, |received| {
            report((received as u64 * 100 / size as u64) as u8);
        })
        .await?;
        verify(&exe, size, expected)?;
        Ok(exe)
    }
}

#[cfg(test)]
fn expected_hash(sums: &str) -> Result<[u8; 32]> {
    asset_hash(sums, EXE)
}

fn asset_hash(sums: &str, asset: &str) -> Result<[u8; 32]> {
    let mut entries = sums.lines().filter_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim() == asset).then_some(hash)
    });
    let hash = entries
        .next()
        .context("Pillfer executable missing from checksum manifest")?;
    ensure!(
        entries.next().is_none(),
        "Duplicate checksum for Pillfer executable"
    );
    let mut expected = [0; 32];
    hex::decode_to_slice(hash, &mut expected)?;
    Ok(expected)
}

fn verify(bytes: &[u8], size: usize, expected: [u8; 32]) -> Result<()> {
    ensure!(bytes.len() == size, "Update size mismatch");
    ensure!(
        Sha256::digest(bytes)[..] == expected,
        "Update SHA-256 mismatch"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            draft,
            prerelease,
            body: None,
            assets: [EXE, SUMS]
                .into_iter()
                .map(|name| Asset {
                    name: name.into(),
                    size: 100,
                    state: "uploaded".into(),
                })
                .collect(),
        }
    }

    #[test]
    fn chooses_newer_published_release_for_the_installed_channel() {
        let releases = || {
            vec![
                release("v0.2.0", false, false),
                release("v0.3.0-alpha.10", false, true),
                release("v0.3.0-alpha.9", false, true),
                release("v0.3.0", true, false),
            ]
        };
        assert!(select(&Version::parse("0.2.0").unwrap(), releases()).is_none());
        assert_eq!(
            select(&Version::parse("0.3.0-alpha.1").unwrap(), releases())
                .unwrap()
                .tag,
            "v0.3.0-alpha.10"
        );
        assert!(select(&Version::parse("0.4.0-alpha.1").unwrap(), releases()).is_none());
        let mut incomplete = release("v1.0.0", false, false);
        incomplete.assets.pop();
        assert!(select(&Version::parse("0.2.0").unwrap(), vec![incomplete]).is_none());
    }

    #[test]
    fn rejects_wrong_binary_and_ambiguous_manifest() {
        let original = b"test exe";
        let line = format!("{}  {EXE}\r\n", hex::encode(Sha256::digest(original)));
        let manifest = format!("ignored  pillfer-win-x64.zip\r\n{line}");
        let digest = expected_hash(&manifest).unwrap();
        assert!(verify(original, original.len(), digest).is_ok());
        assert!(verify(b"fake exe", original.len(), digest).is_err());
        assert!(verify(original, original.len() + 1, digest).is_err());
        assert!(expected_hash(&line.repeat(2)).is_err());
        assert!(expected_hash(&manifest.replace(EXE, "other.exe")).is_err());
    }

    #[tokio::test]
    #[ignore = "fetches and verifies a real public GitHub release"]
    async fn github_release_download() -> Result<()> {
        let update = check_from(&Version::new(0, 1, 0))
            .await?
            .context("No newer published Pillfer package")?;
        let mut progress = 0;
        let bytes = update
            .download_with(|percent| {
                assert!((progress..=100).contains(&percent));
                progress = percent;
            })
            .await?;
        assert_eq!(progress, 100);
        assert!(bytes.starts_with(b"MZ"));
        eprintln!(
            "Verified Pillfer v{} ({} bytes)",
            update.version,
            bytes.len()
        );
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("pillfer.exe");
        fs::write(&exe, b"original")?;
        // Deny adding files to this fixture only. Existing files remain readable.
        let status = Command::new("icacls.exe")
            .arg(dir.path())
            .args(["/deny", "*S-1-1-0:(WD)"])
            .status()?;
        ensure!(status.success(), "Could not restrict the test directory");
        let checked = async {
            ensure!(
                tempfile::tempfile_in(dir.path())
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied),
                "Test directory still allows file creation"
            );
            let mut setup_progress = 0;
            let mut monotonic = true;
            let prepared = prepare_install(exe.clone(), &update, |percent| {
                monotonic &= (setup_progress..=100).contains(&percent);
                setup_progress = percent;
            }).await?;
            let UpdateAction::Setup(path) = prepared else {
                anyhow::bail!("Expected the installer for a restricted directory");
            };
            let size = fs::metadata(&path)?.len();
            ensure!(monotonic && setup_progress == 100, "Invalid installer progress");
            ensure!(fs::read(&exe)? == b"original", "Fixture executable was modified");
            ensure!(fs::read_dir(dir.path())?.count() == 1, "Unexpected file in the test directory");
            eprintln!("Verified Pillfer v{} installer ({size} bytes) for a restricted directory", update.version);
            Ok(())
        }.await;
        let status = Command::new("icacls.exe")
            .arg(dir.path())
            .args(["/remove:d", "*S-1-1-0"])
            .status()?;
        ensure!(status.success(), "Could not restore the test directory ACL");
        checked
    }

    #[test]
    fn replaces_executable_and_restores_it_if_restart_fails() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("pillfer-update-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let result = (|| -> Result<()> {
            let exe = dir.join("pillfer.exe");
            fs::write(&exe, b"original")?;
            let update = replace_executable(&exe, b"replacement")?;
            assert_eq!(fs::read(&exe)?, b"replacement");
            assert_eq!(fs::read(&update.backup)?, b"original");
            assert!(replace_executable(&exe, b"another").is_err());
            assert!(
                update
                    .finish_restart(
                        Err(std::io::Error::other("simulated failure")),
                        &dir.join("launch.ready"),
                        Duration::ZERO
                    )
                    .is_err()
            );
            assert_eq!(fs::read(&exe)?, b"original");

            let update = replace_executable(&exe, b"replacement")?;
            let child = Command::new(std::env::var_os("ComSpec").context("cmd unavailable")?)
                .args(["/d", "/q", "/c", "exit 12"])
                .spawn();
            assert!(
                update
                    .finish_restart(child, &dir.join("exit.ready"), Duration::from_secs(5))
                    .is_err()
            );
            assert_eq!(fs::read(&exe)?, b"original");
            Ok(())
        })();
        fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn can_replace_a_running_windows_executable_in_a_private_directory() -> Result<()> {
        use std::process::Stdio;
        let original =
            std::env::var_os("ComSpec").context("Windows command processor unavailable")?;
        let dir = std::env::temp_dir().join(format!(
            "pillfer-running-update-test-{}",
            std::process::id()
        ));
        fs::create_dir(&dir)?;
        let result = (|| -> Result<()> {
            let exe = dir.join("pillfer-fixture.exe");
            fs::copy(original, &exe)?;
            let mut process = Command::new(&exe)
                .args(["/d", "/q", "/c", "echo ready& set /p pillfer_fixture="])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let attempt = (|| -> Result<()> {
                // CreateProcess can return while the loader still holds the
                // image. Exercise replacement once the child has reached its command.
                use std::io::{BufRead, BufReader};
                let mut line = String::new();
                BufReader::new(process.stdout.take().unwrap()).read_line(&mut line)?;
                ensure!(line.trim() == "ready", "Fixture did not start");
                ensure!(
                    process.try_wait()?.is_none(),
                    "Fixture exited before replacement"
                );
                let bytes = fs::read(&exe)?;
                let update = replace_executable(&exe, &bytes).context("Replace running fixture")?;
                assert_eq!(fs::read(&exe)?, bytes);
                assert_eq!(fs::read(&update.backup)?, bytes);
                assert!(process.try_wait()?.is_none());
                Ok(())
            })();
            drop(process.stdin.take());
            let _ = process.wait();
            attempt
        })();
        fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn pending_update_respects_the_channel_and_is_consumed_once() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("pillfer-pending-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let result = (|| -> Result<()> {
            let exe = dir.join("pillfer.exe");
            let original = b"MZ original";
            let replacement = b"MZ replacement";
            let current = Version::new(0, 2, 9);
            fs::write(&exe, original)?;
            save_pending(&exe, "v0.2.10-preview", replacement)?;
            assert!(apply_pending(&exe, &current, None)?.is_none());
            save_pending(&exe, "v0.2.10", replacement)?;
            assert!(apply_pending(&exe, &current, Some("v0.2.10"))?.is_none());
            assert_eq!(fs::read(&exe)?, original);

            let package = pending_path(&exe);
            let good = fs::read(&package)?;
            let mut corrupted = good.clone();
            *corrupted.last_mut().unwrap() ^= 1;
            fs::write(&package, corrupted)?;
            assert!(apply_pending(&exe, &current, None).is_err());
            assert_eq!(fs::read(&exe)?, original);

            fs::write(&package, good)?;
            let restored = apply_pending(&exe, &current, None)?.unwrap();
            assert_eq!(fs::read(&exe)?, replacement);
            assert!(!package.exists());
            assert!(restored.restore(anyhow::anyhow!("test recovery")).is_err());
            assert_eq!(fs::read(&exe)?, original);
            assert!(apply_pending(&exe, &current, None)?.is_none());
            Ok(())
        })();
        fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn removes_only_the_backup_for_a_confirmed_update() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("pillfer-cleanup-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let result = (|| -> Result<()> {
            let exe = dir.join("pillfer.exe");
            let previous = Version::parse(env!("CARGO_PKG_VERSION"))?;
            let next = Version::new(previous.major + 1, 0, 0);
            fs::write(&exe, b"original")?;
            let update = replace_executable(&exe, b"replacement")?;
            let backup = update.backup.clone();
            let unrelated = backup_path(&exe, &Version::new(0, 1, 0));
            fs::write(&unrelated, b"other backup")?;
            cleanup_confirmed(&exe, &next)?;
            assert!(backup.exists());

            let ready = ready_path(&exe, "123-456");
            fs::write(&ready, next.to_string())?;
            update.confirm_restart(&ready);
            assert!(!ready.exists());
            cleanup_confirmed(&exe, &previous)?;
            assert!(backup.exists());
            assert!(confirmation_path(&exe).exists());

            cleanup_confirmed(&exe, &next)?;
            assert!(!backup.exists());
            assert!(!confirmation_path(&exe).exists());
            assert!(unrelated.exists());
            assert_eq!(fs::read(&exe)?, b"replacement");
            Ok(())
        })();
        fs::remove_dir_all(dir)?;
        result
    }
}
