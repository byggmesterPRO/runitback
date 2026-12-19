//! Updates, from the GitHub releases. When RunItBack starts (opened by hand
//! or with Windows) it checks; while it runs it checks every few hours, and
//! says so only when the menu opens (Alt+Z).
//!
//! With "Install updates automatically" (on by default), a newer release
//! installs when RunItBack starts, or when it's opened again while running:
//! the installer runs silently and starts RunItBack again. With it off, the
//! menu says an update is ready, and Settings has a button to install it.
//!
//! Nothing runs unless it's checked first: the installer's SHA-256 must
//! match the digest GitHub recorded for the release file, and GitHub must
//! hold a build attestation for that exact file (made by this repository's
//! release workflow), so a file uploaded by hand is never installed.
//!
//! Only an installed RunItBack updates itself, not one run from a build
//! folder. Downloads go through Windows' own curl.exe.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, bail};
use parking_lot::{Mutex, RwLock};
use runitback_capture::Controller;
use runitback_core::config::Config;
use runitback_core::{Notice, Status};

pub const REPO: &str = "skidium/runitback";
const NO_WINDOW: u32 = 0x0800_0000;
const RECHECK: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub file: String,
    /// The installer's SHA-256 as GitHub recorded it, lower-case hex.
    pub sha256: String,
}

/// A newer release found, not installed yet.
static PENDING: Mutex<Option<Release>> = Mutex::new(None);
/// The version already announced in the menu.
static ANNOUNCED: Mutex<Option<String>> = Mutex::new(None);

fn curl() -> Command {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut c = Command::new(format!(r"{root}\System32\curl.exe"));
    c.creation_flags(NO_WINDOW);
    c
}

fn api(path: &str) -> anyhow::Result<Vec<u8>> {
    let out = curl()
        .args(["-sSfL", "--max-time", "20", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: RunItBack-updater"])
        .arg(format!("https://api.github.com/repos/{REPO}/{path}"))
        .output()
        .context("running curl")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

/// Whether version `a` ("1.2.10") is newer than `b`.
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.trim_start_matches('v').split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

/// The installer of the latest release, if it's newer than this build and
/// GitHub recorded its digest.
fn parse(json: &[u8], current: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    if !newer(&version, current) {
        return None;
    }
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.starts_with("RunItBack-Setup-") && n.ends_with(".exe")))?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Release { version, url: asset["browser_download_url"].as_str()?.to_string(), file: asset["name"].as_str()?.to_string(), sha256 })
}

pub fn latest() -> anyhow::Result<Option<Release>> {
    Ok(parse(&api("releases/latest")?, env!("CARGO_PKG_VERSION")))
}

/// SHA-256 of a file, by Windows' own implementation.
fn sha256_file(path: &std::path::Path) -> anyhow::Result<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &data, &mut out) }.ok().context("hashing the installer")?;
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether GitHub holds a build attestation for this file in this
/// repository, i.e. the release workflow built it.
fn attested(sha256: &str) -> anyhow::Result<bool> {
    let json = api(&format!("attestations/sha256:{sha256}"))?;
    let v: serde_json::Value = serde_json::from_slice(&json).context("reading the attestation")?;
    Ok(v["attestations"].as_array().is_some_and(|a| !a.is_empty()))
}

/// Installed (Program Files or the per-user Programs folder), not a build.
fn installed() -> bool {
    std::env::current_exe().is_ok_and(|p| !p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")))
}

/// Nothing that an update would cut short: a recording or a stream.
fn idle(status: &Mutex<Status>) -> bool {
    let s = status.lock();
    s.recording.is_none() && s.streaming.is_none() && !s.saving_recording
}

/// Downloads and checks the installer, starts it, then quits; the
/// installer starts RunItBack again (in the background with `startup`).
fn install(r: &Release, ctl: &Controller, startup: bool) -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(&r.file);
    let out = curl().args(["-sSfL", "--max-time", "900", "-o"]).arg(&path).arg(&r.url).output().context("running curl")?;
    if !out.status.success() {
        bail!("download failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let got = sha256_file(&path)?;
    if got != r.sha256 {
        let _ = std::fs::remove_file(&path);
        bail!("the download's SHA-256 ({got}) isn't the release's ({})", r.sha256);
    }
    if !attested(&r.sha256)? {
        let _ = std::fs::remove_file(&path);
        bail!("GitHub has no build attestation for {}: not installing it", r.file);
    }
    tracing::info!("installing {} {} (SHA-256 {got}, attested)", runitback_core::APP_NAME, r.version);
    let mut cmd = Command::new(&path);
    cmd.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]);
    if startup {
        cmd.arg("/STARTUP=1");
    }
    ctl.shutdown();
    cmd.spawn().context("starting the installer")?;
    std::process::exit(0);
}

fn automatic(cfg: &RwLock<Config>) -> bool {
    cfg.read().main.auto_update
}

/// At start: install a newer release now (if updates are automatic); then
/// keep checking.
pub fn start(ctl: Controller, cfg: Arc<RwLock<Config>>, startup: bool) {
    std::thread::spawn(move || {
        let mut first = true;
        loop {
            match latest() {
                Ok(Some(r)) => {
                    tracing::info!("{} {} is available", runitback_core::APP_NAME, r.version);
                    if first && installed() && automatic(&cfg)
                        && let Err(e) = install(&r, &ctl, startup)
                    {
                        tracing::warn!("update to {}: {e:#}", r.version);
                    }
                    *PENDING.lock() = Some(r);
                }
                Ok(None) => {}
                Err(e) => tracing::info!("update check: {e:#}"),
            }
            first = false;
            std::thread::sleep(RECHECK);
        }
    });
}

/// The version waiting to be installed, if any.
pub fn pending() -> Option<String> {
    PENDING.lock().as_ref().map(|r| r.version.clone())
}

/// The menu opened: say once that an update is waiting.
pub fn announce(automatic: bool) {
    let Some(r) = PENDING.lock().clone() else { return };
    let mut said = ANNOUNCED.lock();
    if said.as_deref() == Some(r.version.as_str()) {
        return;
    }
    *said = Some(r.version.clone());
    let app = runitback_core::APP_NAME;
    let text = if automatic {
        format!("{app} {} is available. It installs the next time you open {app}.", r.version)
    } else {
        format!("{app} {} is available. Install it from Settings (the gear, bottom right).", r.version)
    };
    crate::notify(Notice::Info(text));
}

/// The program was opened again while running: install a waiting update
/// (if updates are automatic), unless a recording or stream is going. True
/// if it's installing.
pub fn install_pending(ctl: &Controller, status: &Mutex<Status>, cfg: &RwLock<Config>) -> bool {
    if !automatic(cfg) || !installed() || !idle(status) {
        return false;
    }
    let Some(r) = PENDING.lock().clone() else { return false };
    let ctl = ctl.clone();
    std::thread::spawn(move || {
        if let Err(e) = install(&r, &ctl, false) {
            tracing::warn!("update to {}: {e:#}", r.version);
        }
    });
    true
}

/// "Install update" in Settings.
pub fn install_now(ctl: Controller, status: Arc<Mutex<Status>>) {
    let Some(r) = PENDING.lock().clone() else { return };
    if !idle(&status) {
        crate::notify(Notice::Info("Stop the recording or stream first, then install the update.".into()));
        return;
    }
    if !installed() {
        crate::notify(Notice::Info("This copy isn't installed, so it can't update itself.".into()));
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = install(&r, &ctl, false) {
            tracing::warn!("update to {}: {e:#}", r.version);
            crate::notify(Notice::Error(format!("The update to {} failed: {e:#}", r.version)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.1.10", "0.1.9"));
        assert!(newer("v1.0.0", "0.9.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
    }

    #[test]
    fn picks_the_installer_of_a_newer_release_with_its_digest() {
        let digest = "1c3c239b9d82f71e69a27fec9ba3fba5a4f32e37238829c6862608b00ec3cd0e";
        let json = format!(r#"{{"tag_name":"v0.2.0","assets":[{{"name":"notes.txt","browser_download_url":"x"}},{{"name":"RunItBack-Setup-0.2.0.exe","browser_download_url":"https://example/RunItBack-Setup-0.2.0.exe","digest":"sha256:{digest}"}}]}}"#);
        let r = parse(json.as_bytes(), "0.1.0").unwrap();
        assert_eq!((r.version.as_str(), r.file.as_str(), r.sha256.as_str()), ("0.2.0", "RunItBack-Setup-0.2.0.exe", digest));
        assert!(parse(json.as_bytes(), "0.2.0").is_none(), "not newer");
        assert!(parse(br#"{"tag_name":"v9.0.0","assets":[]}"#, "0.1.0").is_none(), "no installer");
        let no_digest = br#"{"tag_name":"v9.0.0","assets":[{"name":"RunItBack-Setup-9.0.0.exe","browser_download_url":"x"}]}"#;
        assert!(parse(no_digest, "0.1.0").is_none(), "nothing to check it against");
    }

    /// Against the real v0.1.6 release: its digest, the downloaded file's
    /// hash and its attestation all agree (network; run by hand).
    #[test]
    #[ignore]
    fn real_release_checks_out() {
        let r = parse(&api("releases/tags/v0.1.6").unwrap(), "0.1.5").unwrap();
        let path = std::env::temp_dir().join(format!("runitback-check-{}", r.file));
        assert!(curl().args(["-sSfL", "-o"]).arg(&path).arg(&r.url).status().unwrap().success());
        assert_eq!(sha256_file(&path).unwrap(), r.sha256);
        assert!(attested(&r.sha256).unwrap(), "v0.1.6 was built by the release workflow");
        assert!(!attested(&"0".repeat(64)).unwrap_or(false), "an unknown file isn't");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn hashes_like_sha256() {
        let p = std::env::temp_dir().join(format!("runitback-sha-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_file(p);
    }
}
