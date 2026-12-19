//! Writes overlay frames as raw RGB over a solid background, to compare with
//! the reference capture: `cargo run -p runitback-overlay --example snapshot -- <out dir>`.
//! Files: `<name>.rgb` (W×H in the file name); turn into PNGs with ffmpeg.

use runitback_core::Notice;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&dir).unwrap();
    // The reference's backgrounds behind the panel: Geometry Dash red and green.
    let write = |name: &str, (w, h, px): (usize, usize, Vec<u8>), bg: [u8; 3]| {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for p in px.chunks(4) {
            let a = p[3] as f32 / 255.0;
            // Premultiplied BGRA over the background.
            rgb.extend([p[2], p[1], p[0]].iter().zip(bg).map(|(&c, b)| (c as f32 + b as f32 * (1.0 - a)).round() as u8));
        }
        std::fs::write(dir.join(format!("{name}_{w}x{h}.rgb")), rgb).unwrap();
    };
    let red = [122, 1, 26];
    let thumb = runitback_core::Thumb { width: 2, height: 2, bgra: vec![200, 60, 40, 255, 40, 200, 60, 255, 60, 40, 200, 255, 200, 200, 40, 255] };
    write("started", runitback_overlay::snapshot(&Notice::RecordingStarted, 1.0), red);
    write("saving", runitback_overlay::snapshot(&Notice::SavingReplay, 1.0), red);
    write("saved", runitback_overlay::snapshot(&Notice::ReplaySaved(Some(thumb)), 1.0), [98, 144, 0]);
    write("error", runitback_overlay::snapshot(&Notice::Error("The window you are trying to record no longer exists".into()), 1.0), red);
    write("started_150", runitback_overlay::snapshot(&Notice::RecordingStarted, 1.5), red);
    for (i, t) in (0..14).map(|i| (i, i as f32 / 30.0)) {
        if let Some(f) = runitback_overlay::snapshot_at(&Notice::RecordingStarted, 1.0, t, false) {
            write(&format!("in{i:02}"), f, [160, 70, 0]);
        }
        if let Some(f) = runitback_overlay::snapshot_at(&Notice::RecordingStarted, 1.0, t, true) {
            write(&format!("out{i:02}"), f, [160, 140, 0]);
        }
    }
}
