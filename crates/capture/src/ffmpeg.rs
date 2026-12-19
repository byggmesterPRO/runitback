//! The capture/encode process: ffmpeg's `gfxcapture` source (Windows Graphics
//! Capture) hands D3D11 textures straight to NVENC/AMF/QSV, so frames never
//! leave the GPU. Audio arrives as raw f32 PCM on named pipes (see `audio`).

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use runitback_core::config::RecordOptions;
use runitback_core::{Encoder, Encoders, Thumb};
use parking_lot::Mutex;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;

/// Seconds per replay-buffer segment (and the forced keyframe interval).
pub const SEGMENT_SECONDS: u32 = 2;

/// `ffmpeg.exe` beside our exe, else the first on PATH. It must be 8.0 or
/// newer: `gfxcapture` (the WGC source) first shipped there.
pub fn find() -> anyhow::Result<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ffmpeg.exe")));
    let path = match beside.filter(|p| p.exists()) {
        Some(p) => p,
        None => std::env::var_os("PATH")
            .and_then(|paths| std::env::split_paths(&paths).map(|d| d.join("ffmpeg.exe")).find(|p| p.exists()))
            .context("ffmpeg.exe was not found. Put ffmpeg 8.0 or newer next to runitback.exe or on PATH.")?,
    };
    let out = quiet(&path).args(["-hide_banner", "-h", "filter=gfxcapture"]).output().context("could not run ffmpeg")?;
    if !String::from_utf8_lossy(&out.stdout).contains("Filter gfxcapture") {
        bail!("{} has no gfxcapture filter (Windows Graphics Capture). Use ffmpeg 8.0 or newer.", path.display());
    }
    Ok(path)
}

fn quiet(ffmpeg: &Path) -> Command {
    let mut c = Command::new(ffmpeg);
    c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    c
}

/// The filter chain after the capture source that gets D3D11 frames into a
/// form the encoder takes. Only libx264 (picked by hand) leaves the GPU.
fn video_tail(enc: &str, ten_bit: bool) -> &'static str {
    match (enc.ends_with("_qsv"), enc == "libx264", ten_bit) {
        (true, _, false) => ",hwmap=derive_device=qsv,format=qsv",
        (true, _, true) => ",hwmap=derive_device=qsv,format=qsv,vpp_qsv=format=p010",
        (_, true, _) => ",hwdownload,format=bgra",
        _ => "",
    }
}

/// Extra flags that turn on 10-bit output for 8-bit input.
fn ten_bit_args(enc: &str) -> &'static [&'static str] {
    if enc.ends_with("_nvenc") {
        &["-highbitdepth", "1"]
    } else if enc.ends_with("_amf") {
        &["-bit_depth", "10"]
    } else if enc.ends_with("_qsv") {
        &["-profile:v", "main10"]
    } else {
        &[]
    }
}

/// Finds which hardware encoders open on which GPU, by encoding three frames
/// of a blank D3D11 surface with each. On a hybrid laptop the NVIDIA and
/// Intel encoders each only work on their own adapter, so every pair is tried.
pub fn probe(ffmpeg: &Path) -> Encoders {
    let candidates: &[(&str, bool)] = &[
        ("h264_nvenc", false),
        ("hevc_nvenc", false),
        ("hevc_nvenc", true),
        ("av1_nvenc", false),
        ("av1_nvenc", true),
        ("h264_amf", false),
        ("hevc_amf", false),
        ("hevc_amf", true),
        ("av1_amf", false),
        ("av1_amf", true),
        ("h264_qsv", false),
        ("hevc_qsv", false),
        ("hevc_qsv", true),
        ("av1_qsv", false),
        ("av1_qsv", true),
        ("vp9_qsv", false),
    ];
    let works = |enc: &str, ten_bit: bool, adapter: u32| {
        let vf = format!("format=bgra,hwupload{}", video_tail(enc, ten_bit));
        let mut cmd = quiet(ffmpeg);
        cmd.args(["-hide_banner", "-v", "error", "-init_hw_device", &format!("d3d11va=g:{adapter}"), "-filter_hw_device", "g"]);
        cmd.args(["-f", "lavfi", "-i", "color=c=black:s=256x256:r=30", "-vf", &vf, "-frames:v", "3", "-c:v", enc]);
        if ten_bit {
            cmd.args(ten_bit_args(enc));
        }
        cmd.args(["-f", "null", "-"]).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.status().map(|s| s.success()).unwrap_or(false)
    };
    // Adapters 0..4 cover dGPU + iGPU + a virtual display adapter or two;
    // each candidate takes the first adapter it opens on.
    let found: Vec<(usize, Encoder)> = std::thread::scope(|s| {
        let jobs: Vec<_> = candidates
            .iter()
            .enumerate()
            .map(|(i, &(enc, ten))| s.spawn(move || (0..4).find(|&a| works(enc, ten, a)).map(|a| (i, Encoder { name: enc.into(), adapter: a }))))
            .collect();
        jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
    });
    if found.is_empty() {
        // Say why, for the log: usually a driver older than this ffmpeg's
        // NVENC/AMF API, or no hardware encoder at all.
        for enc in ["h264_nvenc", "h264_amf", "h264_qsv"] {
            let out = quiet(ffmpeg)
                .args(["-hide_banner", "-v", "error", "-init_hw_device", "d3d11va=g:0", "-filter_hw_device", "g", "-f", "lavfi", "-i", "color=c=black:s=256x256:r=30", "-vf", "format=bgra,hwupload", "-frames:v", "3", "-c:v", enc, "-f", "null", "-"])
                .output();
            let why = out.map(|o| String::from_utf8_lossy(&o.stderr).lines().filter(|l| !l.trim().is_empty()).take(3).collect::<Vec<_>>().join(" | ")).unwrap_or_default();
            tracing::warn!("{enc} doesn't work here: {why}");
        }
    }
    let first = |pred: &dyn Fn(&str, bool) -> bool| found.iter().filter(|(i, _)| pred(candidates[*i].0, candidates[*i].1)).min_by_key(|(i, _)| *i).map(|(_, e)| e.clone());
    let sw = quiet(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i", "color=s=256x256", "-frames:v", "1", "-c:v", "libx264", "-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let e = Encoders {
        h264: first(&|n, t| n.starts_with("h264") && !t),
        hevc: first(&|n, t| n.starts_with("hevc") && !t),
        hevc_10bit: first(&|n, t| n.starts_with("hevc") && t),
        av1: first(&|n, t| n.starts_with("av1") && !t),
        av1_10bit: first(&|n, t| n.starts_with("av1") && t),
        vp9: first(&|n, _| n.starts_with("vp9")),
        h264_software: sw,
    };
    tracing::info!(?e, "encoder probe");
    e
}

/// What to capture: a monitor or a window, by handle (gfxcapture takes both),
/// or a monitor through Desktop Duplication (`ddagrab`): output `output` of
/// adapter `adapter`, the GPU driving it. Duplication is what Windows 10
/// gets, where Windows Graphics Capture draws a yellow frame round the
/// screen and, capturing the pointer, makes the mouse lag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Monitor(isize),
    Window(isize),
    Duplication { adapter: u32, output: u32, monitor: isize },
}

/// What the process writes.
#[derive(Clone, Debug)]
pub enum Output {
    /// A file; `container` is the final container (a part may be remuxed
    /// into it later), which decides the audio codec.
    File { path: PathBuf, container: String },
    /// A replay ring: 2 s MPEG-TS segments in `dir`, `wrap` of them reused in
    /// turn; `container` is what a save is remuxed into.
    Ring { dir: PathBuf, wrap: u32, container: String },
    /// `extra`: muxer options before the URL (WHIP's `-authorization`).
    Stream { url: String, format: String, extra: Vec<String> },
    /// MPEG-TS on stdout, for the RAM replay buffer; `container` as in `File`.
    /// `offset`: seconds added to every timestamp, so a capture restarted
    /// into the same buffer carries on its timeline.
    Pipe { container: String, offset: f64 },
}

/// One audio track: the pipe inputs mixed into it, and its title.
#[derive(Clone, Debug)]
pub struct Track {
    pub title: String,
    pub pipes: Vec<String>,
}

/// ffmpeg's muxer name for a container extension from the "Container" menu.
pub fn muxer(ext: &str) -> &'static str {
    match ext {
        "mkv" => "matroska",
        "mov" => "mov",
        "flv" => "flv",
        "ts" => "mpegts",
        "m3u8" => "hls",
        "webm" => "webm",
        "whip" => "whip",
        _ => "mp4",
    }
}

/// The audio encoder for a setting and container: FLV and MOV can't hold
/// Opus, WebM can't hold AAC.
pub fn audio_encoder(codec: &str, ext: &str) -> &'static str {
    let opus = match ext {
        "flv" | "mov" => false,
        "webm" => true,
        _ => codec != "aac",
    };
    if opus { "libopus" } else { "aac" }
}

/// Video time = wall time of its first frame (since the graph started) + its
/// own time, minus 0.3 s; `VIDEO_UNLEAD` adds that back after encoding.
/// ffmpeg pauses any stream more than 100 ms ahead of the others, and a
/// paused gfxcapture drops frames (the audio arrives in bursts, often late):
/// inside ffmpeg the video must stay behind, as it was before this sync.
const VIDEO_CLOCK: &str = "setpts='PTS+if(eq(N,0),st(0,(RTCTIME-RTCSTART)/(TB*1000000)-PTS-0.3/TB),ld(0))'";
const VIDEO_UNLEAD: &str = "setts=ts=TS+0.3/TB";
/// Audio time = wall time its first block arrived (less that block's length,
/// as it arrives once full) + samples since. Wall-clock stamps on every
/// block would jitter; samples don't.
const AUDIO_CLOCK: &str = "asetpts='if(eq(N,0),st(0,STARTPTS-NB_SAMPLES/(SR*TB)-RTCSTART/(TB*1000000)),ld(0))+N/(SR*TB)'";

/// Everything after `ffmpeg`, for one capture. Pure, so it is unit-tested.
/// `exclude_metadata` is the global "Exclude personal metadata" option.
pub fn args(cfg: &RecordOptions, exclude_metadata: bool, enc: &Encoder, target: Target, tracks: &[Track], out: &Output) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "warning", "-nostats", "-y"].map(String::from).to_vec();
    let codec = cfg.video_codec.as_str();
    let ten_bit = codec.contains("10bit") || codec.ends_with("_hdr");
    let hw = enc.name != "libx264";
    // The capture device must be the encoder's GPU (hybrid laptops); for
    // Duplication, the GPU driving the monitor (the encoder's, or the CPU).
    let device = match target {
        Target::Duplication { adapter, .. } => Some(adapter),
        _ => hw.then_some(enc.adapter),
    };
    if let Some(d) = device {
        a.extend(["-init_hw_device".into(), format!("d3d11va=g:{d}"), "-filter_hw_device".into(), "g".into()]);
    }
    // A/V sync: the audio pipes open (and start capturing) ~0.3 s before
    // gfxcapture's first frame, and each stream counts from its own start.
    // So both go on the wall clock: audio from when its first block arrived,
    // video from when its first frame did (see `VIDEO_CLOCK`/`AUDIO_CLOCK`).
    if tracks.iter().any(|t| !t.pipes.is_empty()) {
        a.push("-copyts".into());
    }
    for p in tracks.iter().flat_map(|t| &t.pipes) {
        a.extend(["-f", "f32le", "-ar", "48000", "-ac", "2", "-thread_queue_size", "4096", "-use_wallclock_as_timestamps", "1", "-i"].map(String::from));
        a.push(p.clone());
    }

    let src = match target {
        Target::Monitor(h) | Target::Duplication { monitor: h, .. } => format!("hmonitor={h}"),
        Target::Window(h) => format!("hwnd={h}"),
    };
    let size = if cfg.change_video_resolution {
        // A whole screen is stretched to fill the frame when a game changes
        // its resolution (a 4:3 game on a 16:9 screen), as the monitor shows
        // it; the frame is fitted to the screen's shape when capture starts
        // (see the controller), so until then nothing's stretched. A window
        // keeps its shape.
        let mode = if matches!(target, Target::Window(_)) { "scale_aspect" } else { "scale" };
        format!(":width={}:height={}:resize_mode={mode}", cfg.video_width & !1, cfg.video_height & !1)
    } else {
        ":width=-2:height=-2".into() // round odd window sizes down to even
    };
    let fmt = if codec.ends_with("_hdr") { ":output_fmt=10bit" } else { "" };
    let tail = video_tail(&enc.name, ten_bit && !codec.ends_with("_hdr"));
    let mut graph = match target {
        // Duplication draws the pointer into the frame itself, and can't
        // scale: the CPU encoder's frames are scaled on their way to it.
        Target::Duplication { output, .. } => {
            let scale = if cfg.change_video_resolution && !hw {
                format!(",scale=w={}:h={}:flags=fast_bilinear", cfg.video_width & !1, cfg.video_height & !1)
            } else {
                String::new()
            };
            format!("ddagrab=output_idx={output}:framerate={}:draw_mouse={},{VIDEO_CLOCK}{tail}{scale}[v]", cfg.fps.max(1), cfg.record_cursor as u8)
        }
        _ => format!("gfxcapture={src}:max_framerate={}:capture_cursor={}{size}{fmt},{VIDEO_CLOCK}{tail}[v]", cfg.fps, cfg.record_cursor as u8),
    };
    let mut input = 0;
    for (i, t) in tracks.iter().enumerate() {
        let ins: String = (input..input + t.pipes.len()).map(|n| format!("[{n}:a]{AUDIO_CLOCK}[c{n}];")).collect();
        let outs: String = (input..input + t.pipes.len()).map(|n| format!("[c{n}]")).collect();
        input += t.pipes.len();
        // async resampling pads/trims to the input timestamps, keeping A/V in sync.
        if t.pipes.len() == 1 {
            graph += &format!(";{ins}{outs}aresample=async=1000[a{i}]");
        } else {
            graph += &format!(";{ins}{outs}amix=inputs={}:normalize=0,aresample=async=1000[a{i}]", t.pipes.len());
        }
    }
    a.extend(["-filter_complex".into(), graph, "-map".into(), "[v]".into()]);
    for i in 0..tracks.len() {
        a.extend(["-map".into(), format!("[a{i}]")]);
    }

    // Video encoder.
    let is_stream = matches!(out, Output::Stream { .. });
    let fps = cfg.fps.max(1);
    a.extend(["-c:v".into(), enc.name.clone(), "-bsf:v".into(), VIDEO_UNLEAD.into()]);
    let quality = match cfg.video_quality.as_str() {
        "medium" => Some(30),
        "high" => Some(26),
        "very_high" => Some(23),
        "ultra" => Some(19),
        _ => None, // "custom": constant bitrate
    };
    let n = enc.name.as_str();
    if n.ends_with("_nvenc") {
        a.extend(["-preset", "p4", "-tune", "hq"].map(String::from));
    } else if n.ends_with("_amf") {
        a.extend(["-quality", "balanced"].map(String::from));
    } else if n.ends_with("_qsv") {
        a.extend(["-preset", "faster"].map(String::from));
    } else {
        // On the CPU, next to a game: the cheapest x264 there is, frame in,
        // frame out (no lookahead or B-frames holding frames back), split
        // across cores by slices.
        a.extend(["-preset", "ultrafast", "-tune", "zerolatency", "-bf", "0", "-x264-params", "sliced-threads=1:rc-lookahead=0:sync-lookahead=0"].map(String::from));
    }
    match quality {
        Some(q) => {
            let q = q.to_string();
            if n.ends_with("_nvenc") {
                a.extend(["-rc".into(), "vbr".into(), "-cq".into(), q, "-b:v".into(), "0".into()]);
            } else if n.ends_with("_amf") {
                a.extend(["-rc".into(), "cqp".into(), "-qp_i".into(), q.clone(), "-qp_p".into(), q]);
            } else if n.ends_with("_qsv") {
                a.extend(["-global_quality".into(), q]);
            } else {
                a.extend(["-crf".into(), q]);
            }
        }
        None => {
            let k = format!("{}k", cfg.video_bitrate.max(1));
            if n.ends_with("_nvenc") || n.ends_with("_amf") {
                a.extend(["-rc".into(), "cbr".into()]);
            }
            a.extend(["-b:v".into(), k.clone(), "-maxrate".into(), k, "-bufsize".into(), format!("{}k", cfg.video_bitrate.max(1) * 2)]);
        }
    }
    if ten_bit {
        a.extend(ten_bit_args(n).iter().map(|s| s.to_string()));
    }
    // Keyframes every 2 s: replay segments cut on them, streams need them.
    a.extend(["-g".into(), (fps * SEGMENT_SECONDS).to_string()]);
    a.extend(["-force_key_frames".into(), format!("expr:gte(t,n_forced*{SEGMENT_SECONDS})")]);
    if n.ends_with("_nvenc") {
        a.extend(["-forced-idr", "1"].map(String::from));
    }
    a.extend(["-color_range".into(), if cfg.color_range == "full" { "pc" } else { "tv" }.into()]);
    let cfr = match cfg.framerate_mode.as_str() {
        "cfr" => true,
        "vfr" | "content" => false,
        _ => is_stream,
    };
    if cfr {
        a.extend(["-fps_mode".into(), "cfr".into(), "-r".into(), fps.to_string()]);
    } else {
        a.extend(["-fps_mode", "vfr"].map(String::from));
    }

    if !tracks.is_empty() {
        let ext = match out {
            Output::File { container, .. } => container.clone(),
            Output::Stream { format, .. } => format.clone(),
            Output::Ring { container, .. } | Output::Pipe { container, .. } => container.clone(),
        };
        a.extend(["-c:a", audio_encoder(&cfg.audio_codec, &ext), "-b:a", "160k"].map(String::from));
    }
    if exclude_metadata {
        a.extend(["-map_metadata", "-1"].map(String::from));
    } else {
        for (i, t) in tracks.iter().enumerate() {
            a.extend([format!("-metadata:s:a:{i}"), format!("title={}", t.title)]);
        }
    }

    match out {
        Output::File { path, .. } => {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
            if ext == "mkv" {
                // On disk within ~1 s, so a crash or a kill loses at most that.
                a.extend(["-flush_packets", "1", "-cluster_time_limit", "1000"].map(String::from));
            }
            a.extend(["-f".into(), muxer(ext).into(), path.to_string_lossy().into_owned()]);
        }
        Output::Ring { dir, wrap, .. } => {
            a.extend(["-f", "segment", "-segment_time"].map(String::from));
            a.push(SEGMENT_SECONDS.to_string());
            a.extend(["-segment_format", "mpegts", "-segment_wrap"].map(String::from));
            a.push(wrap.to_string());
            a.extend(["-segment_list".into(), dir.join("list.csv").to_string_lossy().into_owned()]);
            a.extend(["-segment_list_type", "csv", "-segment_list_size"].map(String::from));
            a.push(wrap.to_string());
            a.extend(["-reset_timestamps", "0", "-flush_packets", "1"].map(String::from));
            a.push(dir.join("seg%04d.ts").to_string_lossy().into_owned());
        }
        Output::Pipe { offset, .. } => {
            if *offset > 0.0 {
                a.extend(["-output_ts_offset".into(), format!("{offset:.3}")]);
            }
            a.extend(["-f", "mpegts", "-flush_packets", "1", "pipe:1"].map(String::from));
        }
        Output::Stream { url, format, extra } => {
            a.extend(extra.iter().cloned());
            a.extend(["-f".into(), muxer(format).into(), url.clone()]);
        }
    }
    a
}

/// One frame of the target to an image file. `quality` is GSR's image quality
/// ("medium" … "ultra"), used for JPEG; `size` scales it (keeping aspect).
pub fn screenshot_args(target: Target, cursor: bool, size: Option<(u32, u32)>, quality: &str, out: &Path) -> Vec<String> {
    let src = match target {
        Target::Monitor(h) | Target::Duplication { monitor: h, .. } => format!("hmonitor={h}"),
        Target::Window(h) => format!("hwnd={h}"),
    };
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-y"].map(String::from).to_vec();
    if let Target::Duplication { adapter, output, .. } = target {
        // No yellow frame flashing round the screen on Windows 10.
        let scale = size.map(|(w, h)| format!(",scale=w={}:h={}:force_original_aspect_ratio=decrease", w & !1, h & !1)).unwrap_or_default();
        a.extend(["-init_hw_device".into(), format!("d3d11va=g:{adapter}"), "-filter_hw_device".into(), "g".into(), "-filter_complex".into()]);
        a.push(format!("ddagrab=output_idx={output}:framerate=30:draw_mouse={},hwdownload,format=bgra{scale}", cursor as u8));
    } else {
        let size = size.map(|(w, h)| format!(":width={}:height={}:resize_mode=scale_aspect", w & !1, h & !1)).unwrap_or_default();
        a.push("-filter_complex".into());
        a.push(format!("gfxcapture={src}:capture_cursor={}{size},hwdownload,format=bgra", cursor as u8));
    }
    a.extend(["-frames:v", "1"].map(String::from));
    if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")) {
        let q = match quality {
            "medium" => "8",
            "high" => "5",
            "ultra" => "1",
            _ => "3",
        };
        a.extend(["-q:v".into(), q.into(), "-pix_fmt".into(), "yuvj444p".into()]);
    }
    a.extend(["-update".into(), "1".into(), out.to_string_lossy().into_owned()]);
    a
}

/// A running ffmpeg. Its stderr is logged; the last lines are kept to
/// explain a failure in the overlay.
pub struct Process {
    child: Child,
    stdin: Option<ChildStdin>,
    tail: Arc<Mutex<Vec<String>>>,
    pub started: Instant,
}

/// Puts a child process in a job that Windows closes when RunItBack ends,
/// however it ends (a crash, Task Manager): an ffmpeg left behind would
/// record on forever, filling the disk.
fn end_with_us(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    static JOB: std::sync::OnceLock<Option<isize>> = std::sync::OnceLock::new();
    let job = JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as _, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32).ok()?;
        // The handle stays open for the life of RunItBack, by design.
        Some(job.0 as isize)
    });
    if let Some(job) = job
        && let Err(e) = unsafe { AssignProcessToJobObject(windows::Win32::Foundation::HANDLE(*job as _), windows::Win32::Foundation::HANDLE(child.as_raw_handle() as _)) }
    {
        tracing::warn!("ffmpeg won't be stopped if RunItBack crashes: {e}");
    }
}

impl Process {
    /// `stdout`, if given, gets ffmpeg's stdout on a thread of its own.
    pub fn spawn(ffmpeg: &Path, args: &[String], cwd: Option<&Path>, stdout: Option<Box<dyn FnOnce(std::process::ChildStdout) + Send>>) -> anyhow::Result<Self> {
        tracing::info!("ffmpeg {}", args.join(" "));
        let mut cmd = Command::new(ffmpeg);
        // A GPU encoder: above-normal priority, so the game doesn't starve
        // the little CPU work left (muxing, audio). Encoding on the CPU is
        // most of a core or more: at normal priority, beside the game, or the
        // game (and its mouse) would wait for x264.
        let priority = if args.iter().any(|a| a == "libx264") { NORMAL_PRIORITY_CLASS } else { ABOVE_NORMAL_PRIORITY_CLASS };
        cmd.args(args).creation_flags(CREATE_NO_WINDOW | priority);
        cmd.stdin(Stdio::piped()).stdout(if stdout.is_some() { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
        if let Some(d) = cwd {
            cmd.current_dir(d);
        }
        let mut child = cmd.spawn().context("could not start ffmpeg")?;
        end_with_us(&child);
        let stdin = child.stdin.take();
        if let (Some(f), Some(out)) = (stdout, child.stdout.take()) {
            std::thread::Builder::new().name("ffmpeg-stdout".into()).spawn(move || f(out))?;
        }
        let tail = Arc::new(Mutex::new(Vec::new()));
        if let Some(err) = child.stderr.take() {
            let tail = tail.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    tracing::warn!(target: "ffmpeg", "{line}");
                    let mut t = tail.lock();
                    t.push(line);
                    if t.len() > 20 {
                        t.remove(0);
                    }
                }
            });
        }
        Ok(Self { child, stdin, tail, started: Instant::now() })
    }

    /// `Some(success)` once the process has ended.
    pub fn exited(&mut self) -> Option<bool> {
        self.child.try_wait().ok().flatten().map(|s| s.success())
    }

    /// The last thing ffmpeg complained about.
    pub fn last_error(&self) -> String {
        self.tail.lock().iter().rev().find(|l| !l.trim().is_empty()).cloned().unwrap_or_else(|| "ffmpeg stopped".into())
    }

    /// Asks ffmpeg to finish the file ("q" on stdin) and waits; kills it
    /// after 10 s. True if it ended cleanly.
    pub fn stop(mut self) -> bool {
        if let Some(mut s) = self.stdin.take() {
            let _ = s.write_all(b"q");
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(st)) = self.child.try_wait() {
                if !st.success() {
                    tracing::warn!("ffmpeg exited with {:?} while stopping", st.code());
                }
                return st.success();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        tracing::warn!("ffmpeg didn't stop, killing it");
        let _ = self.child.kill();
        let _ = self.child.wait();
        false
    }
}

/// Runs ffmpeg to completion (remux, concat), with an error from its stderr.
pub fn run(ffmpeg: &Path, args: &[&str], cwd: Option<&Path>) -> anyhow::Result<()> {
    let mut cmd = quiet(ffmpeg);
    cmd.args(["-hide_banner", "-v", "error", "-y"]).args(args);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    let out = cmd.output().context("could not run ffmpeg")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("ffmpeg failed"));
    }
    Ok(())
}

/// When a file's first video frame is, in seconds. A capture's audio starts
/// before its first frame (the pipes open first), which players show as black.
pub fn video_start(ffmpeg: &Path, file: &Path) -> Option<f64> {
    let out = quiet(ffmpeg).args(["-hide_banner", "-v", "error", "-i"]).arg(file).args(["-map", "0:v:0", "-frames:v", "1", "-c", "copy", "-f", "framemd5", "-"]).output().ok()?;
    first_pts(&String::from_utf8_lossy(&out.stdout))
}

/// The first packet's pts in seconds, from framemd5 output.
fn first_pts(framemd5: &str) -> Option<f64> {
    let tb = framemd5.lines().find_map(|l| l.strip_prefix("#tb 0:"))?.trim();
    let (num, den) = tb.split_once('/')?;
    let (num, den): (f64, f64) = (num.trim().parse().ok()?, den.trim().parse().ok()?);
    let pts: f64 = framemd5.lines().find(|l| !l.starts_with('#'))?.split(',').nth(2)?.trim().parse().ok()?;
    Some(pts * num / den)
}

/// Like `run`, with `input` fed to ffmpeg's stdin (`-i pipe:0`).
pub fn run_stdin(ffmpeg: &Path, args: &[&str], input: Vec<u8>) -> anyhow::Result<()> {
    let mut cmd = Command::new(ffmpeg);
    cmd.creation_flags(CREATE_NO_WINDOW).args(["-hide_banner", "-v", "error", "-y"]).args(args);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().context("could not run ffmpeg")?;
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output()?;
    let _ = writer.join();
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("ffmpeg failed"));
    }
    Ok(())
}

/// The last frame of a saved video, 96×96 BGRA, for the overlay.
pub fn thumbnail(ffmpeg: &Path, video: &Path) -> Option<Thumb> {
    const S: u32 = 96;
    let out = quiet(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-sseof", "-0.5", "-i"])
        .arg(video)
        .args(["-frames:v", "1", "-vf", &format!("scale={S}:{S}"), "-f", "rawvideo", "-pix_fmt", "bgra", "-"])
        .output()
        .ok()?;
    (out.stdout.len() == (S * S * 4) as usize).then(|| Thumb { width: S, height: S, bgra: out.stdout })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(cfg: &RecordOptions, enc: &str, adapter: u32, out: &Output, tracks: &[Track]) -> String {
        args(cfg, false, &Encoder { name: enc.into(), adapter }, Target::Monitor(65537), tracks, out).join(" ")
    }

    #[test]
    fn nvenc_stays_on_the_gpu_and_uses_its_adapter() {
        let s = joined(&RecordOptions::default(), "h264_nvenc", 1, &Output::File { path: "C:\\v\\a.mp4".into(), container: "mp4".into() }, &[]);
        assert!(s.contains("-init_hw_device d3d11va=g:1 -filter_hw_device g"), "{s}");
        assert!(s.contains(&format!("gfxcapture=hmonitor=65537:max_framerate=60:capture_cursor=1:width=-2:height=-2,{VIDEO_CLOCK}[v]")), "{s}");
        assert!(!s.contains("-copyts"), "no audio, nothing to sync: {s}");
        assert!(s.contains(&format!("-c:v h264_nvenc -bsf:v {VIDEO_UNLEAD}")), "{s}");
        assert!(!s.contains("hwdownload"), "no CPU readback: {s}");
        assert!(s.contains("-rc vbr -cq 23"), "{s}");
        assert!(s.ends_with("-f mp4 C:\\v\\a.mp4"), "{s}");
    }

    #[test]
    fn qsv_maps_and_x264_downloads() {
        let s = joined(&RecordOptions::default(), "h264_qsv", 0, &Output::File { path: "a.mkv".into(), container: "mkv".into() }, &[]);
        assert!(s.contains("[v]") && s.contains(",hwmap=derive_device=qsv,format=qsv[v]"), "{s}");
        assert!(s.ends_with("-f matroska a.mkv"));
        let s = joined(&RecordOptions::default(), "libx264", 0, &Output::File { path: "a.mp4".into(), container: "mp4".into() }, &[]);
        assert!(s.contains("hwdownload") && !s.contains("init_hw_device"), "{s}");
    }

    #[test]
    fn audio_tracks_mix_or_split() {
        let tracks = [
            Track { title: "Desktop".into(), pipes: vec![r"\\.\pipe\a".into(), r"\\.\pipe\b".into()] },
            Track { title: "Mic".into(), pipes: vec![r"\\.\pipe\c".into()] },
        ];
        let s = joined(&RecordOptions::default(), "h264_nvenc", 1, &Output::File { path: "a.flv".into(), container: "flv".into() }, &tracks);
        assert!(s.contains(&format!("[0:a]{AUDIO_CLOCK}[c0];[1:a]{AUDIO_CLOCK}[c1];[c0][c1]amix=inputs=2:normalize=0,aresample=async=1000[a0];[2:a]{AUDIO_CLOCK}[c2];[c2]aresample=async=1000[a1]")), "{s}");
        assert!(s.contains("-copyts") && s.matches("-use_wallclock_as_timestamps 1 -i").count() == 3, "{s}");
        assert!(s.contains("-map [v] -map [a0] -map [a1]"), "{s}");
        assert!(s.contains("-c:a aac"), "flv can't hold opus: {s}");
        assert!(s.contains("-metadata:s:a:1 title=Mic"), "{s}");
    }

    #[test]
    fn ring_and_constant_bitrate() {
        let mut cfg = RecordOptions::default();
        cfg.video_quality = "custom".into();
        cfg.video_bitrate = 20000;
        let s = joined(&cfg, "hevc_nvenc", 1, &Output::Ring { dir: "R".into(), wrap: 18, container: "mp4".into() }, &[]);
        assert!(s.contains("-rc cbr -b:v 20000k -maxrate 20000k -bufsize 40000k"), "{s}");
        assert!(s.contains("-f segment -segment_time 2 -segment_format mpegts -segment_wrap 18"), "{s}");
        assert!(s.contains("-g 120 -force_key_frames expr:gte(t,n_forced*2) -forced-idr 1"), "{s}");
    }

    #[test]
    fn pipe_writes_ts_to_stdout_and_screenshots_download_once() {
        let s = joined(&RecordOptions::default(), "h264_nvenc", 1, &Output::Pipe { container: "flv".into(), offset: 0.0 }, &[Track { title: "A".into(), pipes: vec!["p".into()] }]);
        assert!(s.ends_with("-f mpegts -flush_packets 1 pipe:1"), "{s}");
        assert!(s.contains("-c:a aac"), "codec follows the final container: {s}");
        let s = screenshot_args(Target::Window(42), false, None, "high", Path::new("a.jpg")).join(" ");
        assert!(s.contains("gfxcapture=hwnd=42:capture_cursor=0,hwdownload,format=bgra -frames:v 1 -q:v 5"), "{s}");
    }

    #[test]
    fn first_pts_reads_framemd5() {
        let out = "#format: frame checksums
#version: 2
#hash: MD5
#tb 0: 1/1000
#media_type 0: video
#stream#, dts,        pts, duration,     size, hash
0,        457,        497,       16,      671, a5fa
";
        assert_eq!(first_pts(out), Some(0.497));
        assert_eq!(first_pts(""), None);
    }

    #[test]
    fn duplication_on_the_monitors_gpu() {
        let t = Target::Duplication { adapter: 0, output: 1, monitor: 65537 };
        let mut o = RecordOptions::default();
        o.change_video_resolution = true;
        o.video_width = 1280;
        o.video_height = 720;
        let s = args(&o, false, &Encoder { name: "libx264".into(), adapter: 0 }, t, &[], &Output::Pipe { container: "mp4".into(), offset: 12.5 }).join(" ");
        assert!(s.contains("-init_hw_device d3d11va=g:0"), "the CPU encoder still needs the capture device: {s}");
        assert!(s.contains(&format!("ddagrab=output_idx=1:framerate=60:draw_mouse=1,{VIDEO_CLOCK},hwdownload,format=bgra,scale=w=1280:h=720:flags=fast_bilinear[v]")), "{s}");
        assert!(s.contains("-output_ts_offset 12.500 -f mpegts"), "{s}");
        assert!(!s.contains("gfxcapture"), "{s}");
        // Windows Graphics Capture stretches a screen, keeps a window's shape.
        let s = args(&o, false, &Encoder { name: "h264_nvenc".into(), adapter: 0 }, Target::Monitor(1), &[], &Output::File { path: "a.mkv".into(), container: "mkv".into() }).join(" ");
        assert!(s.contains("width=1280:height=720:resize_mode=scale,"), "{s}");
        let s = args(&o, false, &Encoder { name: "h264_nvenc".into(), adapter: 0 }, Target::Window(1), &[], &Output::File { path: "a.mkv".into(), container: "mkv".into() }).join(" ");
        assert!(s.contains("resize_mode=scale_aspect"), "{s}");
    }

    #[test]
    fn ten_bit_and_hdr() {
        let mut cfg = RecordOptions::default();
        cfg.video_codec = "hevc_10bit".into();
        let s = joined(&cfg, "hevc_nvenc", 1, &Output::File { path: "a.mp4".into(), container: "mp4".into() }, &[]);
        assert!(s.contains("-highbitdepth 1"), "{s}");
        cfg.video_codec = "hevc_hdr".into();
        let s = joined(&cfg, "hevc_nvenc", 1, &Output::File { path: "a.mp4".into(), container: "mp4".into() }, &[]);
        assert!(s.contains(&format!(":output_fmt=10bit,{VIDEO_CLOCK}[v]")), "{s}");
    }
}
