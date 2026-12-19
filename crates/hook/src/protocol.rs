//! The shared memory between RunItBack and its in-game hook. RunItBack
//! creates it (named after the game's process id) before injecting; the
//! hook draws its image on top of every frame the game presents.
//!
//! The image is written under a sequence lock: `seq` is odd while RunItBack
//! writes it, and the hook only uses a copy taken while `seq` stayed even.

use std::sync::atomic::AtomicU32;

pub const MAGIC: u32 = 0x5249_424B; // "RIBK"
pub const HEADER: usize = 64;
pub const MAX_W: usize = 3840;
pub const MAX_H: usize = 2160;
pub const SIZE: usize = HEADER + MAX_W * MAX_H * 4;

#[repr(C)]
pub struct Header {
    pub magic: AtomicU32,
    /// Odd while RunItBack writes the image.
    pub seq: AtomicU32,
    /// The game's frame size (written by the hook).
    pub frame_w: AtomicU32,
    pub frame_h: AtomicU32,
    /// Frames the hook has drawn on: proof it's running.
    pub frames: AtomicU32,
    /// The menu is open: keep keyboard and mouse from the game.
    pub block_input: AtomicU32,
    /// Where the image goes in the frame; w = 0: nothing to draw. The
    /// pixels follow the header: w × h premultiplied BGRA.
    pub x: AtomicU32,
    pub y: AtomicU32,
    pub w: AtomicU32,
    pub h: AtomicU32,
    /// RunItBack's process id: when it's gone, the hook draws nothing and
    /// blocks nothing (it may have crashed with the menu open).
    pub owner: AtomicU32,
}

pub fn name(pid: u32) -> String {
    format!(r"Local\RunItBack.ingame.{pid}")
}
