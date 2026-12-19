//! Updates, from the GitHub releases. When RunItBack starts (opened by hand
//! or with Windows) it checks, and installs a newer release at once: the
//! installer runs silently and starts RunItBack again. While it runs it
//! checks every few hours, and says so only when the menu opens (Alt+Z);
//! opening the program again then installs it.
//!
//! Only an installed RunItBack updates itself, not one run from a build
//! folder. Downloads go through Windows' own curl.exe.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context as _, bail};
use parking_lot::Mutex;
use runitback_capture::Controller;
use runitback_core::{Notice, Status};

pub const REPO: &str = "skidium/runitback";
const NO_WINDOW: u32 = 0x0800_0000;
const RECHECK: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub file: String,
}

/// A newer release found while running, not installed yet.
static PENDING: Mutex<Option<Release>> = Mutex::new(None);
/// The version already announced in the menu.
static ANNOUNCED: Mutex<Option<String>> = Mutex::new(None);

fn curl() -> Command {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut c = Command::new(format!(r"{root}\System32\curl.exe"));
    c.creation_flags(NO_WINDOW);
    c
}

/// Whether version `a` ("1.2.10") is newer than `b`.
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.trim_start_matches('v').split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

/// The installer of the latest release, if it's newer than this build.
fn parse(json: &[u8], current: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    if !newer(&version, current) {
        return None;
    }
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.starts_with("RunItBack-Setup-") && n.ends_with(".exe")))?;
    Some(Release { version, url: asset["browser_download_url"].as_str()?.to_string(), file: asset["name"].as_str()?.to_string() })
}

pub fn latest() -> anyhow::Result<Option<Release>> {
    let out = curl()
        .args(["-sSfL", "--max-time", "20", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: RunItBack-updater"])
        .arg(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .output()
        .context("running curl")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(parse(&out.stdout, env!("CARGO_PKG_VERSION")))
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

/// Downloads and starts the installer, then quits; the installer starts
/// RunItBack again (in the background with `startup`).
fn install(r: &Release, ctl: &Controller, startup: bool) -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(&r.file);
    let out = curl().args(["-sSfL", "--max-time", "900", "-o"]).arg(&path).arg(&r.url).output().context("running curl")?;
    if !out.status.success() {
        bail!("download failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    tracing::info!("installing {} {}", runitback_core::APP_NAME, r.version);
    let mut cmd = Command::new(&path);
    cmd.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]);
    if startup {
        cmd.arg("/STARTUP=1");
    }
    ctl.shutdown();
    cmd.spawn().context("starting the installer")?;
    std::process::exit(0);
}

/// At start: install a newer release now; then keep checking.
pub fn start(ctl: Controller, startup: bool) {
    std::thread::spawn(move || {
        let mut first = true;
        loop {
            match latest() {
                Ok(Some(r)) if first && installed() => {
                    if let Err(e) = install(&r, &ctl, startup) {
                        tracing::warn!("update to {}: {e:#}", r.version);
                    }
                    *PENDING.lock() = Some(r);
                }
                Ok(Some(r)) => {
                    tracing::info!("{} {} is available", runitback_core::APP_NAME, r.version);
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

/// The menu opened: say once that an update is waiting.
pub fn announce() {
    let Some(r) = PENDING.lock().clone() else { return };
    let mut said = ANNOUNCED.lock();
    if said.as_deref() == Some(r.version.as_str()) {
        return;
    }
    *said = Some(r.version.clone());
    crate::notify(Notice::Info(format!("{} {} is available. It installs the next time you open {}.", runitback_core::APP_NAME, r.version, runitback_core::APP_NAME)));
}

/// The program was opened again while running: install a waiting update,
/// unless a recording or stream is going. True if it's installing.
pub fn install_pending(ctl: &Controller, status: &Mutex<Status>) -> bool {
    let Some(r) = PENDING.lock().clone() else { return false };
    if !installed() || !idle(status) {
        return false;
    }
    let ctl = ctl.clone();
    std::thread::spawn(move || {
        if let Err(e) = install(&r, &ctl, false) {
            tracing::warn!("update to {}: {e:#}", r.version);
        }
    });
    true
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
    fn picks_the_installer_of_a_newer_release() {
        let json = br#"{"tag_name":"v0.2.0","assets":[{"name":"notes.txt","browser_download_url":"x"},{"name":"RunItBack-Setup-0.2.0.exe","browser_download_url":"https://example/RunItBack-Setup-0.2.0.exe"}]}"#;
        let r = parse(json, "0.1.0").unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.file, "RunItBack-Setup-0.2.0.exe");
        assert!(parse(json, "0.2.0").is_none(), "not newer");
        assert!(parse(br#"{"tag_name":"v9.0.0","assets":[]}"#, "0.1.0").is_none(), "no installer");
    }
}
