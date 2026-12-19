//! Capture, encoding, replay buffer, audio and hotkeys. Nothing here runs on
//! the UI thread.

pub mod audio;
pub mod controller;
pub mod ffmpeg;
pub mod hotkeys;
pub mod ring;
pub mod win;

pub use controller::{Controller, Notify};
pub use hotkeys::Hotkeys;
