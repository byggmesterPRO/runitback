//! Renders a notification at 2× to raw BGRA (`notice.bgra`), printing its size.
use runitback_core::Notice;

fn main() {
    let (w, h, px) = runitback_overlay::snapshot(&Notice::Info("Replay saved".into()), 2.0);
    std::fs::write("notice.bgra", px).unwrap();
    println!("{w}x{h}");
}
