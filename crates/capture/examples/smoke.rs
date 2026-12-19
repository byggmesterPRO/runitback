//! End-to-end run on real hardware, no UI: RAM replay → save, "save 1 min"
//! with a short buffer (must refuse), disk replay → save, a recording with a
//! pause, and a screenshot.
//! `cargo run --release -p runitback-capture --example smoke -- <out dir> [--record]`

use std::sync::Arc;
use std::time::Duration;

use runitback_capture::Controller;
use runitback_core::config::{AudioTrack, Config};
use runitback_core::{Command, Status};
use parking_lot::{Mutex, RwLock};

fn main() {
    tracing_subscriber::fmt().with_ansi(false).init();
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    let only_record = std::env::args().any(|a| a == "--record");
    let mut cfg = Config::default();
    cfg.replay.save_directory = out.join("Replays");
    cfg.record.save_directory = out.join("Recordings");
    cfg.screenshot.save_directory = out.join("Screenshots");
    cfg.replay.replay_time = 10;
    // Two tracks: desktop audio and the microphone.
    let tracks = vec![AudioTrack::default(), AudioTrack { name: "Mic".into(), audio_inputs: vec!["default_input".into()], application_audio_invert: false }];
    for o in [&mut cfg.replay.record_options, &mut cfg.record.record_options] {
        o.audio_tracks_list = tracks.clone();
    }
    let cfg = Arc::new(RwLock::new(cfg));
    let status = Arc::new(Mutex::new(Status::default()));
    let overlay = runitback_overlay::Overlay::spawn();
    let notify: runitback_capture::Notify = Arc::new(move |n, m| {
        println!("notice: {}", n.text());
        overlay.show(n, m)
    });
    let ctl = Controller::spawn(cfg.clone(), status.clone(), notify);
    let wait = |s: u64| std::thread::sleep(Duration::from_secs(s));
    while status.lock().encoders.is_none() {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("encoders: {:?}", status.lock().encoders);

    if !only_record {
        for storage in ["ram", "disk"] {
            println!("--- replay in {storage}");
            cfg.write().replay.replay_storage = storage.into();
            ctl.send(Command::ToggleReplay);
            wait(8);
            println!("buffer: {} s", status.lock().replay_buffer_seconds);
            ctl.send(Command::SaveReplay);
            ctl.send(Command::SaveReplay1Min); // buffer is 10 s: refused
            wait(3);
            ctl.send(Command::ToggleReplay);
            wait(1);
        }
        ctl.send(Command::TakeScreenshot);
        wait(2);
    }

    ctl.send(Command::ToggleRecording);
    wait(4);
    ctl.send(Command::TogglePause);
    wait(2);
    ctl.send(Command::TogglePause);
    wait(3);
    ctl.send(Command::ToggleRecording);
    wait(5);
    ctl.shutdown();
    println!("done");
}
