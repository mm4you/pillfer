use anyhow::{Context, Result, ensure};
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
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
const EXE: &str = "pillfer-win-x64.exe";
const SUMS: &str = "SHA256SUMS.txt";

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
                let _ = fs::remove_file(ready);
                return Ok(());
            }
            if let Some(status) = child.try_wait()? {
                // The child may have acknowledged immediately before exiting.
                if ready.is_file() {
                    let _ = fs::remove_file(ready);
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
    if let Ok(exe) = std::env::current_exe() {
        if let Err(error) = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(ready_path(&exe, &attempt))
        {
            tracing::warn!("Could not acknowledge update startup: {error}");
        }
    }
}

fn replace_executable(exe: &Path, bytes: &[u8]) -> Result<InstalledUpdate> {
    let backup = exe.with_extension(concat!("exe.", env!("CARGO_PKG_VERSION"), ".old"));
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

pub struct UpdateInstall {
    progress: Arc<AtomicU8>,
    pub result: crossbeam_channel::Receiver<Result<InstalledUpdate>>,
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

    pub fn install(&self, update: Update) -> UpdateInstall {
        let (tx, result) = crossbeam_channel::bounded(1);
        let progress = Arc::new(AtomicU8::new(0));
        let report = progress.clone();
        self.runtime.spawn(async move {
            let result = async {
                let bytes = update
                    .download_with(|percent| report.store(percent, Ordering::Relaxed))
                    .await?;
                ensure!(
                    bytes.starts_with(b"MZ"),
                    "Update is not a Windows executable"
                );
                let exe = std::env::current_exe()?;
                tokio::task::spawn_blocking(move || replace_executable(&exe, &bytes)).await?
            }
            .await;
            let _ = tx.send(result);
        });
        UpdateInstall { progress, result }
    }
}

#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    pub notes: String,
    tag: String,
    size: usize,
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
            if exe.size == 0 || exe.size > 128 * 1024 * 1024 {
                return None;
            }
            Some(Update {
                version,
                notes: release.body.unwrap_or_default(),
                tag: release.tag_name,
                size: exe.size,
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
    async fn download_with(&self, mut report: impl FnMut(u8)) -> Result<Vec<u8>> {
        let client = client()?;
        let base = format!("{PAGE}/download/{}", self.tag);
        let sums = client
            .get(format!("{base}/{SUMS}"))
            .send()
            .await?
            .error_for_status()?;
        let sums = read_limited(sums, 32 * 1024).await?;
        let expected = expected_hash(std::str::from_utf8(&sums)?)?;
        let exe = client
            .get(format!("{base}/{EXE}"))
            .send()
            .await?
            .error_for_status()?;
        let exe = read_with_progress(exe, self.size, |received| {
            report((received as u64 * 100 / self.size as u64) as u8);
        })
        .await?;
        verify(&exe, self.size, expected)?;
        Ok(exe)
    }
}

fn expected_hash(sums: &str) -> Result<[u8; 32]> {
    let mut entries = sums.lines().filter_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim() == EXE).then_some(hash)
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
        Ok(())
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
                .args(["/d", "/q", "/c", "set /p pillfer_fixture="])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            let attempt = (|| -> Result<()> {
                ensure!(
                    process.try_wait()?.is_none(),
                    "Fixture exited before replacement"
                );
                let bytes = fs::read(&exe)?;
                let update = replace_executable(&exe, &bytes)?;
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
}
