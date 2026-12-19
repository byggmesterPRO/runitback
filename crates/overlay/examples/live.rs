//! Shows real notifications on screen, timed so the second arrives while the
//! first is leaving (the case that used to flash an empty green bar):
//! `cargo run -p runitback-overlay --example live`.

use std::time::Duration;

use runitback_core::{Notice, Thumb};

fn main() {
    let o = runitback_overlay::Overlay::spawn();
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    wait(500);
    o.show(Notice::ReplayOn, 0);
    // Entrance ≈ 0.43 s + 4 s shown: at 4.5 s it is leaving.
    wait(4500);
    o.show(Notice::SavingReplay, 0);
    wait(150);
    let thumb = Thumb { width: 2, height: 2, bgra: vec![200, 60, 40, 255, 40, 200, 60, 255, 60, 40, 200, 255, 200, 200, 40, 255] };
    o.show(Notice::ReplaySaved(Some(thumb)), 0);
    wait(6000);
}
