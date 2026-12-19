//! Settings, output paths, hotkey descriptions and the messages shared by the
//! UI, capture and overlay crates. No Win32 here, so it all unit-tests anywhere.

pub mod config;
pub mod hotkey;
pub mod paths;

use std::time::{Duration, Instant};

pub const APP_NAME: &str = "RunItBack";

/// What hotkeys, the tray and the UI ask for. All but `ToggleUi` go to
/// the capture controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    ToggleUi,
    ToggleReplay,
    SaveReplay,
    SaveReplay1Min,
    SaveReplay10Min,
    ToggleRecording,
    TogglePause,
    /// Start/stop recording the focused window.
    ToggleRecordingWindow,
    ToggleStream,
    TakeScreenshot,
    /// A screenshot of the focused window.
    TakeScreenshotWindow,
    /// Esc while the UI is open (registered only then).
    UiBack,
    /// Arrow keys and Enter in the in-game menu (registered only then).
    UiUp,
    UiDown,
    UiLeft,
    UiRight,
    UiEnter,
}

/// A top-right overlay notification (see `runitback_overlay`).
#[derive(Clone, Debug)]
pub enum Notice {
    ReplayOn,
    ReplayOff,
    SavingReplay,
    ReplaySaved(Option<Thumb>),
    RecordingStarted,
    RecordingPaused,
    RecordingResumed,
    SavingRecording,
    RecordingSaved(Option<Thumb>),
    StreamStarted,
    StreamStopped,
    ScreenshotSaved(Option<Thumb>),
    /// Anything else worth saying (in GSR's wording).
    Info(String),
    Error(String),
}

/// A 48×48-ish BGRA frame of the saved clip, shown in the "saved" notice.
#[derive(Clone, Debug)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The overlay's glyph for a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// The green record ring; dimmed while something is being saved.
    Ring { dim: bool },
    Thumb,
    Error,
}

impl Notice {
    pub fn text(&self) -> String {
        match self {
            Notice::ReplayOn => "Instant Replay is on".into(),
            Notice::ReplayOff => "Instant Replay is off".into(),
            Notice::SavingReplay => "Saving Instant Replay".into(),
            Notice::ReplaySaved(_) => "Instant Replay saved".into(),
            Notice::RecordingStarted => "Recording has started".into(),
            Notice::RecordingPaused => "Recording paused".into(),
            Notice::RecordingResumed => "Recording resumed".into(),
            Notice::SavingRecording => "Saving recording".into(),
            Notice::RecordingSaved(_) => "Recording saved".into(),
            Notice::StreamStarted => "Streaming has started".into(),
            Notice::StreamStopped => "Streaming has stopped".into(),
            Notice::ScreenshotSaved(_) => "Screenshot saved".into(),
            Notice::Info(t) | Notice::Error(t) => t.clone(),
        }
    }

    pub fn glyph(&self) -> Glyph {
        match self {
            Notice::ReplaySaved(Some(_)) | Notice::RecordingSaved(Some(_)) | Notice::ScreenshotSaved(Some(_)) => Glyph::Thumb,
            Notice::SavingReplay | Notice::SavingRecording | Notice::ReplayOff | Notice::StreamStopped => Glyph::Ring { dim: true },
            Notice::Error(_) => Glyph::Error,
            _ => Glyph::Ring { dim: false },
        }
    }

    pub fn thumb(&self) -> Option<&Thumb> {
        match self {
            Notice::ReplaySaved(t) | Notice::RecordingSaved(t) | Notice::ScreenshotSaved(t) => t.as_ref(),
            _ => None,
        }
    }

    /// "Saving …" stays up until the matching "saved" replaces it.
    pub fn sticky(&self) -> bool {
        matches!(self, Notice::SavingReplay | Notice::SavingRecording)
    }
}

/// A running capture, as the UI shows it.
#[derive(Clone, Copy, Debug)]
pub struct Running {
    pub started: Instant,
    pub paused_since: Option<Instant>,
    pub paused_total: Duration,
}

impl Running {
    pub fn new() -> Self {
        Self { started: Instant::now(), paused_since: None, paused_total: Duration::ZERO }
    }

    /// Time captured so far, without pauses (the "00:00:00" label).
    pub fn elapsed(&self) -> Duration {
        let end = self.paused_since.unwrap_or_else(Instant::now);
        end.saturating_duration_since(self.started).saturating_sub(self.paused_total)
    }
}

impl Default for Running {
    fn default() -> Self {
        Self::new()
    }
}

/// The hardware encoders ffmpeg could open on this machine.
#[derive(Clone, Debug, Default)]
pub struct Encoders {
    pub h264: Option<Encoder>,
    pub hevc: Option<Encoder>,
    pub hevc_10bit: Option<Encoder>,
    pub av1: Option<Encoder>,
    pub av1_10bit: Option<Encoder>,
    pub vp9: Option<Encoder>,
    pub h264_software: bool,
}

/// An ffmpeg encoder and the D3D11 adapter it works on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encoder {
    pub name: String,
    pub adapter: u32,
}

impl Encoder {
    /// "NVIDIA", "AMD" or "Intel", from the encoder family.
    pub fn vendor(&self) -> &'static str {
        if self.name.ends_with("_nvenc") {
            "NVIDIA"
        } else if self.name.ends_with("_amf") {
            "AMD"
        } else {
            "Intel"
        }
    }
}

impl Encoders {
    /// The encoder for a codec id from the "Video codec" menu, `None` if it
    /// can't be used here. "auto" is the first hardware codec, H264 first.
    pub fn pick(&self, codec: &str) -> Option<Encoder> {
        match codec {
            "auto" => self.h264.clone().or_else(|| self.hevc.clone()).or_else(|| self.av1.clone()),
            "h264" => self.h264.clone(),
            "hevc" => self.hevc.clone(),
            "hevc_10bit" | "hevc_hdr" => self.hevc_10bit.clone(),
            "av1" => self.av1.clone(),
            "av1_10bit" | "av1_hdr" => self.av1_10bit.clone(),
            "vp9" => self.vp9.clone(),
            "h264_software" if self.h264_software => Some(Encoder { name: "libx264".into(), adapter: 0 }),
            _ => None,
        }
    }

    pub fn any_hardware(&self) -> bool {
        self.pick("auto").is_some()
    }
}

/// What the capture controller is doing; the UI polls it.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub replay: Option<Running>,
    /// Seconds of video currently in the replay buffer (the timer above the tile).
    pub replay_buffer_seconds: u64,
    /// The replay length the running buffer was started with.
    pub replay_time: u32,
    pub recording: Option<Running>,
    pub streaming: Option<Running>,
    /// A recording is being finished (joined, moved) after stopping.
    pub saving_recording: bool,
    /// `None` until the encoder probe finishes.
    pub encoders: Option<Encoders>,
    /// A problem the UI should show in a dialog (ffmpeg missing, …).
    pub fatal: Option<String>,
}

/// "HH:MM:SS", as the GTK app's timer labels.
pub fn hms(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_format() {
        assert_eq!(hms(Duration::from_secs(0)), "00:00:00");
        assert_eq!(hms(Duration::from_secs(3723)), "01:02:03");
    }

    #[test]
    fn auto_prefers_h264_and_software_is_explicit() {
        let enc = |n: &str| Some(Encoder { name: n.into(), adapter: 1 });
        let e = Encoders { hevc: enc("hevc_nvenc"), h264_software: true, ..Default::default() };
        assert_eq!(e.pick("auto").unwrap().name, "hevc_nvenc");
        let e = Encoders { h264: enc("h264_nvenc"), ..e };
        assert_eq!(e.pick("auto").unwrap().name, "h264_nvenc");
        assert_eq!(e.pick("h264_software").unwrap().name, "libx264");
        assert!(Encoders::default().pick("auto").is_none(), "auto never falls back to x264");
    }
}
