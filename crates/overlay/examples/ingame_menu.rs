//! Renders the in-game menu to raw BGRA (`menu.bgra`, 1920×1080), to look at:
//! `ffmpeg -f rawvideo -pix_fmt bgra -s 1920x1080 -i menu.bgra menu.png`.
use runitback_overlay::ingame::*;

fn main() {
    let tile = |t, s: &str, a| Tile { title: t, status: s.into(), active: a };
    let m = MenuModel {
        title: "RunItBack".into(),
        tint: [0x76, 0xB9, 0x00],
        shot_hotkey: "Alt+F1".into(),
        window_hotkey: "Alt+Shift+F1".into(),
        tiles: [tile("Instant Replay", "On", true), tile("Record", "Not recording", false), tile("Broadcast LIVE", "Not broadcasting", false)],
        mic_on: true,
        focus: 3,
        open: Some(OpenMenu {
            cell: 3,
            rows: vec![
                Row { label: "Turn off".into(), glyph: Some(RowGlyph::Stop), hotkey: "Alt+Shift+F10".into() },
                Row { label: "Save".into(), glyph: Some(RowGlyph::Play), hotkey: "Alt+F10".into() },
            ],
            selected: 1,
        }),
        disabled: vec![2, 6, 7, 9, 10],
        hint: "Arrow keys: move    Enter: select    Esc: back".into(),
    };
    std::fs::write("menu.bgra", render_menu(&m, 1920, 1080)).unwrap();
}
