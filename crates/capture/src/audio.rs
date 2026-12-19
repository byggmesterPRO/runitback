//! Audio capture with WASAPI: output devices through loopback ("what you
//! hear"), input devices (mics), and single processes (process loopback,
//! Windows 10 2004+). Each source is pumped as raw 48 kHz stereo f32 into a
//! named pipe that ffmpeg reads as an input.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::os::windows::io::FromRawHandle;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows::core::HSTRING;

const RATE: u64 = 48_000;
const FRAME_BYTES: usize = 8; // stereo f32

/// What one pump records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// An output device's loopback; `None` is the default output.
    Loopback(Option<String>),
    /// An input device; `None` is the default input.
    Mic(Option<String>),
    /// One process tree's audio, or everything except it (`include: false`).
    Process { pid: u32, include: bool },
}

/// Audio devices: (input id, label, is output). Ids follow GSR's
/// ("default_output", "default_input", "device:…"), with the direction kept
/// in ours: "device:out:<endpoint>" / "device:in:<endpoint>".
pub fn devices() -> Vec<(String, String, bool)> {
    let mut list = vec![("default_output".to_string(), "Default output device".to_string(), true), ("default_input".into(), "Default input device".into(), false)];
    let _ = wasapi::initialize_mta().ok();
    let Ok(e) = DeviceEnumerator::new() else { return list };
    for (dir, prefix) in [(Direction::Render, "out"), (Direction::Capture, "in")] {
        let Ok(col) = e.get_device_collection(dir) else { continue };
        for d in col.into_iter().flatten() {
            let (Ok(id), Ok(name)) = (d.get_id(), d.get_friendlyname()) else { continue };
            list.push((format!("device:{prefix}:{id}"), name, prefix == "out"));
        }
    }
    list
}

/// The Source for a device input id from `devices()`.
pub fn device_source(id: &str) -> Source {
    match id {
        "default_input" => Source::Mic(None),
        _ => match id.strip_prefix("device:").and_then(|r| r.split_once(':')) {
            Some(("in", ep)) => Source::Mic(Some(ep.into())),
            Some(("out", ep)) => Source::Loopback(Some(ep.into())),
            _ => Source::Loopback(None),
        },
    }
}

/// Processes with an audio session on any output device: (pid, exe name).
pub fn audio_sessions() -> Vec<(u32, String)> {
    let _ = wasapi::initialize_mta().ok();
    let mut out = Vec::new();
    let Ok(e) = DeviceEnumerator::new() else { return out };
    let Ok(col) = e.get_device_collection(Direction::Render) else { return out };
    for dev in col.into_iter().flatten() {
        let Ok(sessions) = dev.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
        for s in (&sessions).into_iter().flatten() {
            let Ok(pid) = s.get_process_id() else { continue };
            if pid == 0 || pid == std::process::id() {
                continue;
            }
            if let Some(exe) = crate::win::process_name(pid) {
                out.push((pid, exe));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A pump thread feeding one named pipe.
pub struct Pump {
    pub path: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Pump {
    /// Creates the pipe now (so ffmpeg can open it as soon as it starts) and a
    /// thread that starts capturing once ffmpeg has connected.
    pub fn start(source: Source) -> anyhow::Result<Self> {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = format!(r"\\.\pipe\runitback-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let handle = unsafe { CreateNamedPipeW(&HSTRING::from(path.as_str()), PIPE_ACCESS_OUTBOUND, PIPE_TYPE_BYTE | PIPE_WAIT, 1, 1 << 20, 0, 0, None) };
        if handle == INVALID_HANDLE_VALUE {
            bail!("could not create audio pipe: {}", std::io::Error::last_os_error());
        }
        let pipe = unsafe { File::from_raw_handle(handle.0) };
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name("audio".into()).spawn(move || {
            if let Err(e) = pump(&source, pipe, &flag) {
                if !flag.load(Ordering::Relaxed) {
                    tracing::warn!(?source, "audio capture ended: {e:#}");
                }
            }
        })?;
        Ok(Self { path, stop, thread: Some(thread) })
    }

    /// Marks the pump as stopping, so the broken pipe when ffmpeg exits
    /// isn't reported as an error. Call before stopping ffmpeg.
    pub fn signal(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Call after ffmpeg has exited (writes then fail and the thread ends).
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Unblocks a thread still waiting for ffmpeg to connect.
        let _ = std::fs::OpenOptions::new().read(true).open(&self.path);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn pump(source: &Source, mut pipe: File, stop: &AtomicBool) -> anyhow::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let h = windows::Win32::Foundation::HANDLE(pipe.as_raw_handle());
    if let Err(e) = unsafe { ConnectNamedPipe(h, None) } {
        if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
            return Err(e).context("audio pipe connect");
        }
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let _ = wasapi::initialize_mta().ok();
    let mut client = open(source)?;
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
    let mode = StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 2_000_000 };
    client.initialize_client(&format, Direction::Capture, mode, None).context("initialize audio client")?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;

    let start = Instant::now();
    let mut written: u64 = 0; // frames
    let mut q: VecDeque<u8> = VecDeque::new();
    let zeros = vec![0u8; RATE as usize / 10 * FRAME_BYTES];
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(10));
        while let Some(n) = capture.get_next_packet_size()? {
            if n == 0 {
                break;
            }
            let before = q.len();
            let info = capture.read_from_device_to_deque(&mut q)?;
            if info.flags.silent {
                q.range_mut(before..).for_each(|b| *b = 0);
            }
        }
        if !q.is_empty() {
            let (a, b) = q.as_slices();
            pipe.write_all(a)?;
            pipe.write_all(b)?;
            written += (q.len() / FRAME_BYTES) as u64;
            q.clear();
        }
        // Loopback delivers nothing while nothing plays; fill the gap with
        // silence so the track keeps pace with the video. 50 ms of slack
        // keeps it from racing real packets that are merely late.
        let due = (start.elapsed().as_secs_f64() * RATE as f64) as u64;
        while written + RATE / 20 < due {
            let frames = (due - written - RATE / 100).min((zeros.len() / FRAME_BYTES) as u64);
            pipe.write_all(&zeros[..frames as usize * FRAME_BYTES])?;
            written += frames;
        }
    }
    let _ = client.stop_stream();
    Ok(())
}

fn open(source: &Source) -> anyhow::Result<AudioClient> {
    let device = |dir: Direction, id: &Option<String>| -> anyhow::Result<AudioClient> {
        let e = DeviceEnumerator::new()?;
        let d = match id {
            Some(id) => e.get_device(id)?,
            None => e.get_default_device(dir)?,
        };
        Ok(d.get_iaudioclient()?)
    };
    Ok(match source {
        Source::Loopback(id) => device(Direction::Render, id)?,
        Source::Mic(id) => device(Direction::Capture, id)?,
        Source::Process { pid, include } => AudioClient::new_application_loopback_client(*pid, *include)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_ids_map_to_sources() {
        assert_eq!(device_source("default_output"), Source::Loopback(None));
        assert_eq!(device_source("default_input"), Source::Mic(None));
        assert_eq!(device_source("device:in:{0.0.1}.{x}"), Source::Mic(Some("{0.0.1}.{x}".into())));
        assert_eq!(device_source("device:out:{0.0.0}.{y}"), Source::Loopback(Some("{0.0.0}.{y}".into())));
    }
}
