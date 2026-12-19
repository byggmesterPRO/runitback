//! Where videos go: `Videos\RunItBack\Recordings` and `Videos\RunItBack\Replays`.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::APP_NAME;

/// The user's Videos known folder (FOLDERID_Videos via `dirs`), plus the app name.
pub fn videos_root() -> PathBuf {
    let videos = dirs::video_dir().or_else(|| dirs::home_dir().map(|h| h.join("Videos"))).unwrap_or_else(|| PathBuf::from("."));
    videos.join(APP_NAME)
}

pub fn recordings_dir() -> PathBuf {
    videos_root().join("Recordings")
}

pub fn replays_dir() -> PathBuf {
    videos_root().join("Replays")
}

/// The Pictures known folder plus the app name, as GSR saves screenshots to Pictures.
pub fn screenshots_dir() -> PathBuf {
    dirs::picture_dir().or_else(|| dirs::home_dir().map(|h| h.join("Pictures"))).unwrap_or_else(|| PathBuf::from(".")).join(APP_NAME)
}

/// `%APPDATA%\RunItBack`, for the settings file and the log.
pub fn data_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join(APP_NAME)
}

/// Creates `dir` if needed and reserves a fresh `<kind>_<date>_<time>.<ext>`
/// in it (an empty file, created atomically, so two saves in the same second
/// get `_2`, `_3`, … instead of overwriting each other).
pub fn reserve_output(dir: &Path, kind: &str, ext: &str) -> std::io::Result<PathBuf> {
    reserve(dir, &format!("{kind}_{}", chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")), ext)
}

/// GSR's names: `<Kind>_<date>_<time>.<ext>`, or `<App> - <date> <time>.<ext>`
/// when saves are named after the captured application.
pub fn reserve_for(dir: &Path, kind: &str, app: Option<&str>, ext: &str) -> std::io::Result<PathBuf> {
    match app {
        Some(app) => reserve(dir, &format!("{app} - {}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")), ext),
        None => reserve_output(dir, kind, ext),
    }
}

/// Reserves `<stem>.<ext>` in `dir` (creating it), or `<stem>_2.<ext>`, … if taken.
pub fn reserve(dir: &Path, stem: &str, ext: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for n in 1..10_000 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}_{n}.{ext}") };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(ErrorKind::AlreadyExists, "no free file name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_videos_app_kind() {
        let r = recordings_dir();
        assert!(r.ends_with(Path::new(APP_NAME).join("Recordings")), "{r:?}");
        assert!(replays_dir().ends_with(Path::new(APP_NAME).join("Replays")));
        assert_eq!(r.parent(), replays_dir().parent());
    }

    #[test]
    fn reserve_creates_dirs_and_never_collides() {
        let dir = std::env::temp_dir().join(format!("runitback-test-{}", std::process::id())).join("Replays");
        let a = reserve_output(&dir, "Replay", "mp4").unwrap();
        let b = reserve_output(&dir, "Replay", "mp4").unwrap();
        let c = reserve_output(&dir, "Replay", "mp4").unwrap();
        assert!(a.exists() && b.exists() && c.exists());
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert!(a.file_name().unwrap().to_string_lossy().starts_with("Replay_"));
        assert_eq!(a.extension().unwrap(), "mp4");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
