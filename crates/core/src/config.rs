//! Every setting, in gpu-screen-recorder-ui's shape (`include/Config.hpp`):
//! per-mode record options, audio tracks, replay storage and autostart, the
//! screenshot settings and global options. Saved to `%APPDATA%\RunItBack\config.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::hotkey::{Hotkey, MOD_ALT, MOD_SHIFT};
use crate::paths;

/// One audio track: the inputs mixed into it. Input ids: "default_output",
/// "default_input", "device:<WASAPI endpoint id>" or "app:<exe name>".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioTrack {
    pub name: String,
    pub audio_inputs: Vec<String>,
    pub application_audio_invert: bool,
}

impl Default for AudioTrack {
    fn default() -> Self {
        Self { name: String::new(), audio_inputs: vec!["default_output".into()], application_audio_invert: false }
    }
}

/// What is captured and how it's encoded; each mode has its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordOptions {
    /// "focused_monitor", "window" or a monitor device name (`\\.\DISPLAY1`).
    pub record_area_option: String,
    pub video_width: u32,
    pub video_height: u32,
    pub fps: u32,
    pub video_bitrate: u32,
    pub change_video_resolution: bool,
    pub audio_tracks_list: Vec<AudioTrack>,
    pub color_range: String,
    pub video_quality: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub framerate_mode: String,
    pub advanced_view: bool,
    pub record_cursor: bool,
    pub show_notifications: bool,
}

impl Default for RecordOptions {
    fn default() -> Self {
        Self {
            record_area_option: "focused_monitor".into(),
            video_width: 1920,
            video_height: 1080,
            fps: 60,
            video_bitrate: 8000,
            change_video_resolution: false,
            audio_tracks_list: vec![AudioTrack::default()],
            color_range: "limited".into(),
            video_quality: "very_high".into(),
            video_codec: "auto".into(),
            audio_codec: "opus".into(),
            framerate_mode: "auto".into(),
            advanced_view: false,
            record_cursor: true,
            show_notifications: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MainConfig {
    pub exclude_metadata: bool,
    pub rounded_corners: bool,
    pub show_tray_icon: bool,
    /// "enable_hotkeys" or "disable_hotkeys".
    pub hotkeys_enable_option: String,
    /// "" (GPU vendor colour), "amd" (red), "nvidia" (green) or "intel" (blue).
    pub tint_color: String,
    /// "slow", "normal" or "fast".
    pub notification_speed: String,
    pub show_hide_hotkey: Option<Hotkey>,
    /// Keep the menu and notifications out of recordings, replays, screenshots
    /// and screen sharing (Parsec, Discord…).
    pub hide_ui_from_capture: bool,
    /// "auto" (low-end settings when encoding on the CPU), "low" or "normal".
    pub performance_mode: String,
    /// Install a newer release (checked first) when RunItBack starts,
    /// without asking. Off: the menu says one is ready, Settings installs it.
    pub auto_update: bool,
}

impl Default for MainConfig {
    fn default() -> Self {
        Self {
            exclude_metadata: false,
            rounded_corners: true,
            show_tray_icon: true,
            hotkeys_enable_option: "enable_hotkeys".into(),
            tint_color: String::new(),
            notification_speed: "normal".into(),
            show_hide_hotkey: Some(Hotkey::new(MOD_ALT, 0x5A)), // Alt + Z
            hide_ui_from_capture: false,
            performance_mode: "auto".into(),
            auto_update: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamingConfig {
    pub record_options: RecordOptions,
    /// "twitch", "youtube", "rumble", "kick", "whip" or "custom".
    pub streaming_service: String,
    pub youtube_key: String,
    pub twitch_key: String,
    pub rumble_key: String,
    pub kick_url: String,
    pub kick_key: String,
    pub whip_url: String,
    pub whip_bearer_token: String,
    pub custom_url: String,
    pub custom_key: String,
    pub custom_container: String,
    pub start_stop_hotkey: Option<Hotkey>,
}

impl Default for StreamingConfig {
    fn default() -> Self {
        Self {
            record_options: RecordOptions { video_quality: "custom".into(), framerate_mode: "cfr".into(), ..Default::default() },
            streaming_service: "twitch".into(),
            youtube_key: String::new(),
            twitch_key: String::new(),
            rumble_key: String::new(),
            kick_url: String::new(),
            kick_key: String::new(),
            whip_url: String::new(),
            whip_bearer_token: String::new(),
            custom_url: String::new(),
            custom_key: String::new(),
            custom_container: "flv".into(),
            start_stop_hotkey: Some(Hotkey::new(MOD_ALT, 0x77)), // Alt + F8
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordConfig {
    pub record_options: RecordOptions,
    /// "no", "yes" or "yes_only_games".
    pub organize_into_folders: String,
    pub name_after_captured_application: String,
    pub custom_script: String,
    pub save_video_to_clipboard: bool,
    pub save_directory: PathBuf,
    pub container: String,
    pub start_stop_hotkey: Option<Hotkey>,
    pub pause_unpause_hotkey: Option<Hotkey>,
    pub start_stop_window_hotkey: Option<Hotkey>,
}

impl Default for RecordConfig {
    fn default() -> Self {
        Self {
            record_options: RecordOptions::default(),
            organize_into_folders: "yes_only_games".into(),
            name_after_captured_application: "yes".into(),
            custom_script: String::new(),
            save_video_to_clipboard: false,
            save_directory: paths::recordings_dir(),
            container: "mp4".into(),
            start_stop_hotkey: Some(Hotkey::new(MOD_ALT, 0x78)),          // Alt + F9
            pause_unpause_hotkey: Some(Hotkey::new(MOD_ALT, 0x76)),       // Alt + F7
            start_stop_window_hotkey: Some(Hotkey::new(MOD_SHIFT, 0x78)), // Shift + F9
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayConfig {
    pub record_options: RecordOptions,
    /// "dont_turn_on_automatically", "turn_on_at_system_startup" or "turn_on_at_game_launch".
    pub turn_on_replay_automatically_mode: String,
    pub organize_into_folders: String,
    pub name_after_captured_application: String,
    pub custom_script: String,
    pub restart_replay_on_save: bool,
    pub suspend_replay_while_recording: bool,
    pub only_start_replay_if_power_supply_connected: bool,
    pub save_video_to_clipboard: bool,
    pub save_directory: PathBuf,
    pub container: String,
    pub replay_time: u32,
    /// "ram" or "disk".
    pub replay_storage: String,
    pub start_stop_hotkey: Option<Hotkey>,
    pub save_hotkey: Option<Hotkey>,
    pub save_1_min_hotkey: Option<Hotkey>,
    pub save_10_min_hotkey: Option<Hotkey>,
}

impl Default for ReplayConfig {
    fn default() -> Self {
        Self {
            record_options: RecordOptions { video_quality: "custom".into(), ..Default::default() },
            turn_on_replay_automatically_mode: "dont_turn_on_automatically".into(),
            organize_into_folders: "yes_only_games".into(),
            name_after_captured_application: "yes".into(),
            custom_script: String::new(),
            restart_replay_on_save: false,
            suspend_replay_while_recording: true,
            only_start_replay_if_power_supply_connected: false,
            save_video_to_clipboard: false,
            save_directory: paths::replays_dir(),
            container: "mp4".into(),
            replay_time: 60,
            replay_storage: "ram".into(),
            start_stop_hotkey: Some(Hotkey::new(MOD_ALT | MOD_SHIFT, 0x79)), // Alt + Shift + F10
            save_hotkey: Some(Hotkey::new(MOD_ALT, 0x79)),                   // Alt + F10
            save_1_min_hotkey: Some(Hotkey::new(MOD_ALT, 0x7A)),             // Alt + F11
            save_10_min_hotkey: Some(Hotkey::new(MOD_ALT, 0x7B)),            // Alt + F12
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotConfig {
    pub record_area_option: String,
    pub image_width: u32,
    pub image_height: u32,
    pub change_image_resolution: bool,
    /// "medium", "high", "very_high" or "ultra".
    pub image_quality: String,
    /// "jpg" or "png".
    pub image_format: String,
    pub record_cursor: bool,
    pub organize_into_folders: String,
    pub name_after_captured_application: String,
    pub save_screenshot_to_clipboard: bool,
    pub save_screenshot_to_disk: bool,
    pub show_notifications: bool,
    pub save_directory: PathBuf,
    pub take_screenshot_hotkey: Option<Hotkey>,
    pub take_screenshot_window_hotkey: Option<Hotkey>,
    pub custom_script: String,
}

impl Default for ScreenshotConfig {
    fn default() -> Self {
        Self {
            record_area_option: "focused_monitor".into(),
            image_width: 1920,
            image_height: 1080,
            change_image_resolution: false,
            image_quality: "very_high".into(),
            image_format: "jpg".into(),
            record_cursor: true,
            organize_into_folders: "yes_only_games".into(),
            name_after_captured_application: "yes".into(),
            save_screenshot_to_clipboard: false,
            save_screenshot_to_disk: true,
            show_notifications: true,
            save_directory: paths::screenshots_dir(),
            take_screenshot_hotkey: Some(Hotkey::new(0, 0x2C)),                 // Print Screen
            take_screenshot_window_hotkey: Some(Hotkey::new(MOD_SHIFT, 0x2C)),  // Shift + Print Screen
            custom_script: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub main: MainConfig,
    pub streaming: StreamingConfig,
    pub record: RecordConfig,
    pub replay: ReplayConfig,
    pub screenshot: ScreenshotConfig,
}

impl Config {
    pub fn path() -> PathBuf {
        paths::data_dir().join("config.json")
    }

    /// The saved settings, or the defaults if there are none or they don't parse.
    pub fn load() -> Self {
        match std::fs::read_to_string(Self::path()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("config.json unreadable, using defaults: {e}");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Writes to a temp file first so a crash mid-save can't truncate the settings.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// Every hotkey and what it does; unset ones are left out. Empty when
    /// keyboard hotkeys are disabled in the global settings.
    pub fn hotkeys(&self) -> Vec<(Hotkey, crate::Command)> {
        use crate::Command::*;
        if self.main.hotkeys_enable_option == "disable_hotkeys" {
            return Vec::new();
        }
        [
            (self.main.show_hide_hotkey, ToggleUi),
            (self.replay.start_stop_hotkey, ToggleReplay),
            (self.replay.save_hotkey, SaveReplay),
            (self.replay.save_1_min_hotkey, SaveReplay1Min),
            (self.replay.save_10_min_hotkey, SaveReplay10Min),
            (self.record.start_stop_hotkey, ToggleRecording),
            (self.record.pause_unpause_hotkey, TogglePause),
            (self.record.start_stop_window_hotkey, ToggleRecordingWindow),
            (self.streaming.start_stop_hotkey, ToggleStream),
            (self.screenshot.take_screenshot_hotkey, TakeScreenshot),
            (self.screenshot.take_screenshot_window_hotkey, TakeScreenshotWindow),
        ]
        .into_iter()
        .filter_map(|(h, c)| h.map(|h| (h, c)))
        .collect()
    }

    /// GSR's "Reset hotkeys to default".
    pub fn reset_hotkeys(&mut self) {
        let d = Config::default();
        self.main.show_hide_hotkey = d.main.show_hide_hotkey;
        self.replay.start_stop_hotkey = d.replay.start_stop_hotkey;
        self.replay.save_hotkey = d.replay.save_hotkey;
        self.replay.save_1_min_hotkey = d.replay.save_1_min_hotkey;
        self.replay.save_10_min_hotkey = d.replay.save_10_min_hotkey;
        self.record.start_stop_hotkey = d.record.start_stop_hotkey;
        self.record.pause_unpause_hotkey = d.record.pause_unpause_hotkey;
        self.record.start_stop_window_hotkey = d.record.start_stop_window_hotkey;
        self.streaming.start_stop_hotkey = d.streaming.start_stop_hotkey;
        self.screenshot.take_screenshot_hotkey = d.screenshot.take_screenshot_hotkey;
        self.screenshot.take_screenshot_window_hotkey = d.screenshot.take_screenshot_window_hotkey;
    }

    /// GSR's "Clear hotkeys" (show/hide UI stays, or the UI would be unreachable).
    pub fn clear_hotkeys(&mut self) {
        self.replay.start_stop_hotkey = None;
        self.replay.save_hotkey = None;
        self.replay.save_1_min_hotkey = None;
        self.replay.save_10_min_hotkey = None;
        self.record.start_stop_hotkey = None;
        self.record.pause_unpause_hotkey = None;
        self.record.start_stop_window_hotkey = None;
        self.streaming.start_stop_hotkey = None;
        self.screenshot.take_screenshot_hotkey = None;
        self.screenshot.take_screenshot_window_hotkey = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_and_missing_fields_default() {
        let mut c = Config::default();
        c.replay.record_options.audio_tracks_list.push(AudioTrack { name: "Mic".into(), audio_inputs: vec!["default_input".into()], application_audio_invert: false });
        c.replay.replay_time = 90;
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        let partial: Config = serde_json::from_str(r#"{"replay": {"replay_time": 30}}"#).unwrap();
        assert_eq!(partial.replay.replay_time, 30);
        assert_eq!(partial.replay.replay_storage, "ram");
        assert_eq!(partial.record.container, "mp4");
    }

    #[test]
    fn default_hotkeys_are_gsrs_and_distinct() {
        let c = Config::default();
        let keys: Vec<_> = c.hotkeys().into_iter().map(|(h, _)| h).collect();
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(keys.len(), 11);
        assert_eq!(unique.len(), keys.len());
        assert_eq!(c.main.show_hide_hotkey.unwrap().to_string(), "Alt + Z");
        assert_eq!(c.replay.save_hotkey.unwrap().to_string(), "Alt + F10");
    }

    #[test]
    fn clear_and_reset() {
        let mut c = Config::default();
        c.clear_hotkeys();
        assert_eq!(c.hotkeys().len(), 1, "only show/hide stays");
        c.reset_hotkeys();
        assert_eq!(c, Config::default());
        c.main.hotkeys_enable_option = "disable_hotkeys".into();
        assert!(c.hotkeys().is_empty());
    }
}
