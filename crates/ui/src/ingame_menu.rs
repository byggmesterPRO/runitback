//! The main menu inside an exclusive-fullscreen game (see `ingame`): the
//! same cells and tile menus as `front.rs`, driven by the arrow keys, Enter
//! and Esc (the game keeps the mouse), drawn by
//! `runitback_overlay::ingame::render_menu`.

use std::time::Duration;

use runitback_core::{Command, Notice};
use runitback_overlay::ingame::{CELLS, MenuModel, OpenMenu, Row, RowGlyph, Tile};
use gpui_kit::*;

use crate::app::Overlay;
use crate::theme;

/// Settings, performance, the gallery, the camera: they need the desktop.
const DESKTOP_ONLY: [usize; 5] = [2, 6, 7, 9, 10];
/// The microphone cell, and `front.rs`'s owner number for its menu.
const MIC_CELL: usize = 8;
const MIC_OWNER: usize = 3;

pub struct InGame {
    focus: usize,
    /// The open tile menu: its cell and selected row.
    open: Option<(usize, usize)>,
    /// What's on screen, to redraw only on a change.
    shown: String,
}

impl Overlay {
    pub(crate) fn open_ingame(&mut self, cx: &mut Context<Self>) {
        self.ingame = Some(InGame { focus: 4, open: None, shown: String::new() });
        self.visible = true;
        self.apply_hotkeys();
        self.draw_ingame(true);
        cx.notify();
    }

    pub(crate) fn close_ingame(&mut self, cx: &mut Context<Self>) {
        self.ingame = None;
        self.visible = false;
        crate::ingame::set_menu(None);
        self.apply_hotkeys();
        cx.notify();
    }

    /// The open tile's rows: (action id for `menu_action`, row).
    fn ingame_rows(&self, cell: usize) -> Vec<(&'static str, Row)> {
        let c = self.cfg.read();
        let hk = |h: Option<runitback_core::hotkey::Hotkey>| h.map(|h| h.compact()).unwrap_or_default();
        let row = |id, label: &str, glyph, hotkey| (id, Row { label: label.into(), glyph, hotkey });
        let rec = self.st.recording;
        let paused = rec.is_some_and(|r| r.paused_since.is_some());
        match cell {
            3 if self.st.replay.is_some() => vec![
                row("start", "Turn off", Some(RowGlyph::Stop), hk(c.replay.start_stop_hotkey)),
                row("save", "Save", None, hk(c.replay.save_hotkey)),
                row("save_1", "Save last minute", None, hk(c.replay.save_1_min_hotkey)),
            ],
            3 => vec![row("start", "Turn on", Some(RowGlyph::Play), hk(c.replay.start_stop_hotkey))],
            4 if rec.is_some() => vec![
                row("start", "Stop and save", Some(RowGlyph::Stop), hk(c.record.start_stop_hotkey)),
                row("pause", if paused { "Resume" } else { "Pause" }, Some(if paused { RowGlyph::Play } else { RowGlyph::Pause }), hk(c.record.pause_unpause_hotkey)),
            ],
            4 => vec![row("start", "Start", Some(RowGlyph::Play), hk(c.record.start_stop_hotkey))],
            5 => {
                let on = self.st.streaming.is_some();
                vec![row("start", if on { "Stop" } else { "Start" }, Some(if on { RowGlyph::Stop } else { RowGlyph::Play }), hk(c.streaming.start_stop_hotkey))]
            }
            _ => {
                let mic = mic_on(&c);
                vec![row("mic_on", "Always on", mic.then_some(RowGlyph::Play), String::new()), row("mic_off", "Off", (!mic).then_some(RowGlyph::Play), String::new())]
            }
        }
    }

    fn ingame_model(&self) -> Option<MenuModel> {
        let g = self.ingame.as_ref()?;
        let c = self.cfg.read();
        let hk = |h: Option<runitback_core::hotkey::Hotkey>| h.map(|h| h.compact()).unwrap_or_default();
        let st = &self.st;
        let rec = st.recording;
        let paused = rec.is_some_and(|r| r.paused_since.is_some());
        let record_status = if st.saving_recording && rec.is_none() {
            "Saving"
        } else if rec.is_none() {
            "Not recording"
        } else if paused {
            "Paused"
        } else {
            "Recording"
        };
        let tint = theme::tint_for(&c.main.tint_color, self.tint_vendor());
        let tint = [tint.r, tint.g, tint.b].map(|v| (v * 255.0).round() as u8);
        let mic = mic_on(&c);
        Some(MenuModel {
            title: runitback_core::APP_NAME.into(),
            tint,
            shot_hotkey: hk(c.screenshot.take_screenshot_hotkey),
            window_hotkey: hk(c.screenshot.take_screenshot_window_hotkey),
            tiles: [
                Tile { title: "Instant Replay", status: if st.replay.is_some() { "On" } else { "Off" }.into(), active: st.replay.is_some() },
                Tile { title: "Record", status: record_status.into(), active: rec.is_some() },
                Tile { title: "Broadcast LIVE", status: if st.streaming.is_some() { "Broadcasting" } else { "Not broadcasting" }.into(), active: st.streaming.is_some() },
            ],
            mic_on: mic,
            focus: g.focus,
            open: g.open.map(|(cell, selected)| OpenMenu { cell, rows: self.ingame_rows(cell).into_iter().map(|(_, r)| r).collect(), selected }),
            disabled: DESKTOP_ONLY.to_vec(),
            hint: "\u{2190} \u{2191} \u{2192} \u{2193}  Move        Enter  Select        Esc  Back".into(),
        })
    }

    /// Draws the menu in the game, if it changed (or `force`).
    pub(crate) fn draw_ingame(&mut self, force: bool) {
        let Some(model) = self.ingame_model() else { return };
        let (w, h) = crate::ingame::frame_size();
        let key = format!("{model:?}{w}x{h}");
        let g = self.ingame.as_mut().unwrap();
        if !force && g.shown == key {
            return;
        }
        g.shown = key;
        let px = runitback_overlay::ingame::render_menu(&model, w, h);
        crate::ingame::set_menu(Some((w, h, px)));
    }

    pub(crate) fn ingame_key(&mut self, key: Command, cx: &mut Context<Self>) {
        let Some(g) = self.ingame.as_mut() else { return };
        match (key, g.open) {
            (Command::UiBack, Some(_)) => g.open = None,
            (Command::UiBack, None) => return self.close_ingame(cx),
            (Command::UiUp | Command::UiDown, Some((cell, sel))) => {
                let n = self.ingame_rows(cell).len().max(1);
                let sel = if key == Command::UiUp { (sel + n - 1) % n } else { (sel + 1) % n };
                self.ingame.as_mut().unwrap().open = Some((cell, sel));
            }
            (Command::UiLeft | Command::UiRight, Some(_)) => {}
            (Command::UiEnter, Some((cell, sel))) => {
                let Some((id, _)) = self.ingame_rows(cell).into_iter().nth(sel) else { return };
                let owner = if cell == MIC_CELL { MIC_OWNER } else { cell - 3 };
                if owner == MIC_OWNER {
                    // Changes a setting: nothing to keep out of the video.
                    self.menu_action(owner, id, cx);
                    if let Some(g) = self.ingame.as_mut() {
                        g.open = None;
                    }
                } else {
                    let cmd = match (owner, id) {
                        (0, "start") => Command::ToggleReplay,
                        (0, "save") => Command::SaveReplay,
                        (0, "save_1") => Command::SaveReplay1Min,
                        (1, "start") => Command::ToggleRecording,
                        (1, "pause") => Command::TogglePause,
                        _ => Command::ToggleStream,
                    };
                    return self.ingame_run(cmd, cx);
                }
            }
            (Command::UiEnter, None) => match g.focus {
                0 => return self.ingame_run(Command::TakeScreenshot, cx),
                1 => return self.ingame_run(Command::TakeScreenshotWindow, cx),
                cell @ (3 | 4 | 5 | MIC_CELL) => g.open = Some((cell, 0)),
                _ => crate::notify(Notice::Info("Open RunItBack outside the game for this.".into())),
            },
            (dir, None) => g.focus = neighbour(g.focus, dir),
            _ => {}
        }
        self.draw_ingame(false);
        cx.notify();
    }

    /// Closes the menu, then runs `cmd` once the game has drawn a frame
    /// without it: the menu is in the game's frames, so it'd be in the
    /// screenshot or the clip's last moment otherwise.
    fn ingame_run(&mut self, cmd: Command, cx: &mut Context<Self>) {
        self.close_ingame(cx);
        let ctl = self.ctl.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            ctl.send(cmd);
        });
    }
}

fn mic_on(c: &runitback_core::config::Config) -> bool {
    c.replay.record_options.audio_tracks_list.iter().any(|t| t.audio_inputs.iter().any(|i| i == "default_input"))
}

/// The cell an arrow key moves to: the nearest one that way, preferring
/// ones in line.
pub fn neighbour(from: usize, dir: Command) -> usize {
    let centre = |i: usize| {
        let (x, y, w, h) = CELLS[i];
        (x + w / 2.0, y + h / 2.0)
    };
    let (fx, fy) = centre(from);
    (0..CELLS.len())
        .filter(|&i| i != from)
        .filter_map(|i| {
            let (x, y) = centre(i);
            let (along, across) = match dir {
                Command::UiLeft => (fx - x, y - fy),
                Command::UiRight => (x - fx, y - fy),
                Command::UiUp => (fy - y, x - fx),
                Command::UiDown => (y - fy, x - fx),
                _ => return None,
            };
            (along > 1.0).then_some((i, along + 2.0 * across.abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
        .unwrap_or(from)
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui_kit's glob has its own `test`.
    use super::neighbour;
    use runitback_core::Command;

    #[test]
    fn arrows_move_like_the_layout() {
        // Screenshot → Window → Settings down the left column.
        assert_eq!(neighbour(0, Command::UiDown), 1);
        assert_eq!(neighbour(1, Command::UiDown), 2);
        assert_eq!(neighbour(2, Command::UiDown), 2, "the bottom stays put");
        // Across the tiles, from the left column into the replay tile.
        assert_eq!(neighbour(1, Command::UiRight), 3);
        assert_eq!(neighbour(3, Command::UiRight), 4);
        assert_eq!(neighbour(5, Command::UiRight), 7, "the tile's centre row is the gallery's");
        assert_eq!(neighbour(4, Command::UiLeft), 3);
        // The three small buttons.
        assert_eq!(neighbour(8, Command::UiRight), 9);
        assert_eq!(neighbour(9, Command::UiUp), 7);
    }
}
