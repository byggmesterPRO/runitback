//! The main menu, matched to the in-game overlay in the reference screenshot
//! (1920×1080). Every element is placed at the reference's coordinates;
//! horizontal ones are relative to the screen centre, and all are scaled by
//! height / 1080.
//!
//! - **Panels:** x 320–560, 600–1320 and 1360–1600, y 160–400, black at
//!   87 %.
//! - **Hover:** the hovered cell turns solid black with a 3 px green outline.
//! - **Open tile:** solid black with a 3 px green bar on top, and its menu
//!   below as 44 px rows.
//! - **Text:** Segoe UI Bold 17.9 px for titles and labels, regular 15.6 px
//!   for statuses (grey 145) and 11.4 px for hotkeys (grey 128). These sizes
//!   were fitted to the reference's word widths.
//! - **Icons:** our own drawings, sized and placed on the reference's icon
//!   bounding boxes.

use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use runitback_core::{Command, paths};

use crate::app::{Mode, Overlay, Page};
use crate::theme::{self, Icon, rgba8};
use crate::widgets::Ui;

/// Where a text's cap height starts below its box top, as a fraction of the
/// font size, for Segoe UI with line height = font size.
const CAP_OFFSET: f32 = 0.214;

const PANEL_ALPHA: u8 = 222;
const STATUS_GREY: u8 = 145;
const HOTKEY_GREY: u8 = 128;
const BOLD: f32 = 17.9;
const STATUS: f32 = 15.6;
const HOTKEY: f32 = 11.4;
const MENU_TEXT: f32 = 15.6;

/// Dropdown owners: tiles 0–2, the microphone button 3.
const MIC: usize = 3;

/// Reference pixels → logical pixels.
#[derive(Clone, Copy)]
pub struct Geo {
    k: f32,
    sf: f32,
    mid: f32,
}

impl Geo {
    pub fn new(ui: Ui, window: &Window) -> Self {
        let vp = window.viewport_size();
        let sf = ui.s.sf;
        Self { k: ui.s.h / 1080.0, sf, mid: f32::from(vp.width) * sf / 2.0 }
    }
    /// A length.
    pub fn l(&self, v: f32) -> Pixels {
        px((v * self.k).round() / self.sf)
    }
    /// An x coordinate of the reference (screen centre at 960).
    pub fn x(&self, v: f32) -> Pixels {
        px((self.mid + (v - 960.0) * self.k).round() / self.sf)
    }
    /// A y coordinate.
    pub fn y(&self, v: f32) -> Pixels {
        self.l(v)
    }
    pub fn font(&self, v: f32) -> Pixels {
        px(v * self.k / self.sf)
    }
}

/// Text whose cap height starts at `cap_top`; `x` is its left edge, or its
/// centre with `centred`.
pub fn text(g: Geo, s: impl Into<SharedString>, x: f32, cap_top: f32, size: f32, bold: bool, color: Rgba, centred: bool) -> Div {
    // Measured against the reference: Segoe UI's cap sits this much lower
    // than the em-based estimate, more at bigger sizes.
    let nudge = if size >= 17.0 { 2.0 } else if size >= 13.0 { 1.0 } else { 0.0 };
    let top = g.y(cap_top - CAP_OFFSET * size + nudge);
    let d = div().absolute().top(top).h(g.font(size)).line_height(g.font(size)).text_size(g.font(size)).text_color(color).whitespace_nowrap().when(bold, |d| d.font_weight(FontWeight::BOLD));
    if centred {
        // Bold centred text lands 1 px left of the reference otherwise.
        let shift = if bold { 1.0 } else { 0.0 };
        d.left(g.x(x + shift) - g.l(200.0)).w(g.l(400.0)).flex().justify_center().child(s.into())
    } else {
        d.left(g.x(x)).child(s.into())
    }
}

/// An SVG icon filling the reference box (x0, y0)–(x1, y1).
pub fn svg_at(g: Geo, path: &'static str, x0: f32, y0: f32, x1: f32, y1: f32) -> Svg {
    svg().path(path).absolute().left(g.x(x0)).top(g.y(y0)).w(g.l(x1 - x0 + 1.0)).h(g.l(y1 - y0 + 1.0)).text_color(gpui_kit::white())
}

fn grey(v: u8) -> Rgba {
    rgba8(v, v, v, 255)
}

struct Item {
    id: &'static str,
    label: &'static str,
    glyph: Option<Icon>,
    hotkey: String,
}

impl Overlay {
    pub fn front_page(&mut self, ui: Ui, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let g = Geo::new(ui, window);
        let c = self.cfg.read().clone();
        let st = self.st.clone();
        let hk = |h: Option<runitback_core::hotkey::Hotkey>| h.map(|h| h.compact()).unwrap_or_default();
        let white = theme::white();

        let mut page = div().absolute().size_full();
        for (x0, x1) in [(320.0, 560.0), (600.0, 1320.0), (1360.0, 1600.0)] {
            page = page.child(div().absolute().left(g.x(x0)).top(g.y(160.0)).w(g.l(x1 - x0)).h(g.l(240.0)).bg(rgba8(0, 0, 0, PANEL_ALPHA)));
        }

        // Left column: screenshot actions.
        let shot_hk = hk(c.screenshot.take_screenshot_hotkey);
        let window_hk = hk(c.screenshot.take_screenshot_window_hotkey);
        page = page
            .child(self.cell(g, "l-shot", 320.0, 160.0, 240.0, 80.0, false).on_click(cx.listener(|this, _, _, cx| this.act(Command::TakeScreenshot, cx))))
            .child(self.cell(g, "l-window", 320.0, 240.0, 240.0, 80.0, false).on_click(cx.listener(|this, _, _, cx| this.act(Command::TakeScreenshotWindow, cx))))
            .child(self.cell(g, "l-settings", 320.0, 320.0, 240.0, 80.0, false).on_click(cx.listener(|this, _, _, cx| this.go(Page::Screenshot, cx))))
            .child(svg_at(g, "menu/screenshot.svg", 349.0, 182.0, 384.0, 217.0))
            .child(text(g, "Screenshot", 401.0, 185.0, BOLD, true, white, false))
            .child(text(g, shot_hk, 401.0, 208.0, HOTKEY, false, grey(HOTKEY_GREY), false))
            .child(svg_at(g, "menu/window.svg", 347.0, 262.0, 386.0, 297.0))
            .child(text(g, "Window", 401.0, 265.0, BOLD, true, white, false))
            .child(text(g, window_hk, 401.0, 288.0, HOTKEY, false, grey(HOTKEY_GREY), false))
            .child(svg_at(g, "menu/gear.svg", 348.0, 341.0, 385.0, 378.0))
            .child(text(g, "Settings", 401.0, 345.0, BOLD, true, white, false))
            .child(text(g, "Screenshots", 401.0, 368.0, HOTKEY, false, grey(HOTKEY_GREY), false));

        // Centre: the three tiles.
        let replay_on = st.replay.is_some();
        let rec = st.recording;
        let paused = rec.is_some_and(|r| r.paused_since.is_some());
        let streaming = st.streaming.is_some();
        let record_status = if st.saving_recording && rec.is_none() {
            "Saving"
        } else if rec.is_none() {
            "Not recording"
        } else if paused {
            "Paused"
        } else {
            "Recording"
        };
        let tiles = [
            ("Instant Replay", replay_on, if replay_on { "On" } else { "Off" }),
            ("Record", rec.is_some(), record_status),
            ("Broadcast LIVE", streaming, if streaming { "Broadcasting" } else { "Not broadcasting" }),
        ];
        for (i, (title, active, status)) in tiles.into_iter().enumerate() {
            let x0 = 600.0 + 240.0 * i as f32;
            let tile_cx = x0 + 120.0;
            let open = self.open_tile == Some(i);
            let color = if active { ui.c.tint } else { white };
            page = page
                .child(self.cell(g, ["t-replay", "t-record", "t-stream"][i], x0, 160.0, 240.0, 240.0, open).on_click(cx.listener(move |this, _, _, cx| {
                    this.open_tile = if this.open_tile == Some(i) { None } else { Some(i) };
                    this.open_combo = None;
                    cx.notify();
                })))
                .child(text(g, title, tile_cx, 185.0, BOLD, true, white, true))
                .child(match i {
                    0 => svg_at(g, "menu/replay.svg", 676.0, 225.0, 764.0, 333.0).text_color(color).into_any_element(),
                    1 => svg_at(g, "menu/record.svg", 917.0, 236.0, 1014.0, 328.0).text_color(color).into_any_element(),
                    _ => svg_at(g, "menu/stream.svg", 1150.0, 230.0, 1249.0, 328.0).text_color(color).into_any_element(),
                })
                .child(text(g, status, tile_cx, 363.0, STATUS, active, if active { ui.c.tint } else { grey(STATUS_GREY) }, true));
        }

        // Right column: performance, gallery, and the three buttons.
        let videos = paths::videos_root();
        let mic_on = c.replay.record_options.audio_tracks_list.iter().any(|t| t.audio_inputs.iter().any(|i| i == "default_input"));
        page = page
            .child(self.cell(g, "r-perf", 1360.0, 160.0, 240.0, 80.0, false).on_click(cx.listener(|this, _, _, cx| {
                // There's no performance overlay here; Task Manager shows the same numbers.
                let _ = std::process::Command::new("taskmgr.exe").spawn();
                this.hide(cx);
            })))
            .child(self.cell(g, "r-gallery", 1360.0, 240.0, 240.0, 80.0, false).on_click(cx.listener(move |this, _, _, cx| {
                open_folder(&videos);
                this.hide(cx);
            })))
            .child(self.cell(g, "r-mic", 1360.0, 320.0, 80.0, 80.0, self.open_tile == Some(MIC)).on_click(cx.listener(|this, _, _, cx| {
                this.open_tile = if this.open_tile == Some(MIC) { None } else { Some(MIC) };
                cx.notify();
            })))
            .child(self.cell(g, "r-cam", 1440.0, 320.0, 80.0, 80.0, false))
            .child(self.cell(g, "r-settings", 1520.0, 320.0, 80.0, 80.0, false).on_click(cx.listener(|this, _, _, cx| this.go(Page::Global, cx))))
            .child(svg_at(g, "menu/bars.svg", 1391.0, 184.0, 1422.0, 215.0))
            .child(text(g, "Performance", 1440.0, 193.0, BOLD, true, white, false))
            .child(svg_at(g, "menu/gallery.svg", 1387.0, 260.0, 1426.0, 299.0))
            .child(text(g, "Gallery", 1440.0, 273.0, BOLD, true, white, false))
            .child(svg_at(g, if mic_on { "menu/mic.svg" } else { "menu/mic-off.svg" }, 1385.0, 340.0, 1414.0, 379.0))
            .child(svg_at(g, "menu/camera-off.svg", 1460.0, 345.0, 1499.0, 374.0))
            .child(svg_at(g, "menu/gear.svg", 1540.0, 340.0, 1579.0, 379.0));

        // The open menu.
        if let Some(open) = self.open_tile {
            let settings = || Item { id: "settings", label: "Settings", glyph: None, hotkey: String::new() };
            let (x0, items): (f32, Vec<Item>) = match open {
                0 if replay_on => (
                    600.0,
                    vec![
                        Item { id: "start", label: "Turn off", glyph: Some(Icon::stop), hotkey: hk(c.replay.start_stop_hotkey) },
                        Item { id: "save", label: "Save", glyph: Some(Icon::save), hotkey: hk(c.replay.save_hotkey) },
                        settings(),
                    ],
                ),
                0 => (600.0, vec![Item { id: "start", label: "Turn on", glyph: Some(Icon::play), hotkey: hk(c.replay.start_stop_hotkey) }, settings()]),
                1 if rec.is_some() => (
                    840.0,
                    vec![
                        Item { id: "start", label: "Stop and save", glyph: Some(Icon::stop), hotkey: hk(c.record.start_stop_hotkey) },
                        Item { id: "pause", label: if paused { "Resume" } else { "Pause" }, glyph: Some(if paused { Icon::play } else { Icon::pause }), hotkey: hk(c.record.pause_unpause_hotkey) },
                        settings(),
                    ],
                ),
                1 => (840.0, vec![Item { id: "start", label: "Start", glyph: Some(Icon::play), hotkey: hk(c.record.start_stop_hotkey) }, settings()]),
                2 => (
                    1080.0,
                    vec![Item { id: "start", label: if streaming { "Stop" } else { "Start" }, glyph: Some(if streaming { Icon::stop } else { Icon::play }), hotkey: hk(c.streaming.start_stop_hotkey) }, settings()],
                ),
                _ => (
                    1360.0,
                    vec![
                        Item { id: "mic_on", label: "Always on", glyph: mic_on.then_some(Icon::play), hotkey: String::new() },
                        Item { id: "mic_off", label: "Off", glyph: (!mic_on).then_some(Icon::play), hotkey: String::new() },
                        Item { id: "mic_settings", label: "Settings", glyph: None, hotkey: String::new() },
                    ],
                ),
            };
            page = page.child(self.menu(g, ui, open, x0, items, cx));
        }
        page
    }

    /// A cell that turns solid black with a 3 px green outline on hover (or
    /// while `held`, for the mic button with its menu open).
    #[allow(clippy::too_many_arguments)]
    fn cell(&self, g: Geo, id: &'static str, x0: f32, y0: f32, w: f32, h: f32, held: bool) -> Stateful<Div> {
        let tint = self.ui_tint();
        let tile = h == 240.0;
        div()
            .id(id)
            .absolute()
            .left(g.x(x0))
            .top(g.y(y0))
            .w(g.l(w))
            .h(g.l(h))
            .border(g.l(3.0))
            .border_color(transparent_black())
            // An open tile: solid black, the green bar on top only.
            .when(held && tile, |d| d.bg(rgba8(0, 0, 0, 255)).child(div().absolute().top(-g.l(3.0)).left(-g.l(3.0)).w(g.l(w)).h(g.l(3.0)).bg(tint)))
            .when(held && !tile, |d| d.bg(rgba8(0, 0, 0, 255)).border_color(tint))
            .when(!held, |d| d.hover(move |s| s.bg(rgba8(0, 0, 0, 255)).border_color(tint)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn ui_tint(&self) -> Rgba {
        let c = self.cfg.read();
        theme::tint_for(&c.main.tint_color, self.tint_vendor())
    }

    /// The menu under a tile: 44 px rows, glyph at 15 px, label at 41 px,
    /// hotkey ending 14 px from the right, a hairline between rows.
    fn menu(&self, g: Geo, ui: Ui, owner: usize, x0: f32, items: Vec<Item>, cx: &mut Context<Self>) -> Div {
        let tint = ui.c.tint;
        let mut list = div().absolute().left(g.x(x0)).top(g.y(400.0)).w(g.l(240.0)).flex().flex_col().bg(rgba8(0, 0, 0, 255));
        for (i, item) in items.into_iter().enumerate() {
            let id = item.id;
            let b = g.l(3.0);
            let row = div()
                .id(("menu", owner * 10 + i))
                .relative()
                .w_full()
                .h(g.l(44.0))
                .border(b)
                .border_color(transparent_black())
                .hover(move |s| s.border_color(tint))
                .when(i > 0, |d| d.child(div().absolute().top(-b).left(-b).w(g.l(240.0)).h(px(1.0)).bg(rgba8(40, 40, 40, 255))))
                .when_some(item.glyph, |d, glyph| d.child(div().absolute().left(g.l(15.0) - b).top_0().h_full().flex().items_center().child(theme::icon(glyph, g.l(14.0), theme::white()))))
                .child(div().absolute().left(g.l(41.0) - b).top_0().h_full().flex().items_center().text_size(g.font(MENU_TEXT)).text_color(ui.c.text).whitespace_nowrap().child(item.label))
                .child(div().absolute().right(g.l(14.0) - b).top_0().h_full().flex().items_center().text_size(g.font(HOTKEY)).text_color(grey(HOTKEY_GREY + 32)).child(item.hotkey))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| this.menu_action(owner, id, cx)));
            list = list.child(row);
        }
        list
    }

    pub(crate) fn menu_action(&mut self, owner: usize, id: &str, cx: &mut Context<Self>) {
        self.open_tile = None;
        if owner == MIC {
            match id {
                "mic_on" | "mic_off" => {
                    let on = id == "mic_on";
                    // The microphone joins (or leaves) the first audio track of every mode.
                    self.edit(cx, |c| {
                        for o in [&mut c.replay.record_options, &mut c.record.record_options, &mut c.streaming.record_options] {
                            if let Some(t) = o.audio_tracks_list.first_mut() {
                                t.audio_inputs.retain(|i| i != "default_input");
                                if on {
                                    t.audio_inputs.push("default_input".into());
                                }
                            }
                        }
                    });
                }
                _ => self.go(Page::Settings(Mode::Record), cx),
            }
            return;
        }
        let mode = [Mode::Replay, Mode::Record, Mode::Stream][owner];
        let cmd = match (mode, id) {
            (_, "settings") => return self.go(Page::Settings(mode), cx),
            (Mode::Replay, "start") => Command::ToggleReplay,
            (Mode::Replay, "save") => Command::SaveReplay,
            (Mode::Record, "start") => Command::ToggleRecording,
            (Mode::Record, "pause") => Command::TogglePause,
            (Mode::Stream, "start") => Command::ToggleStream,
            _ => return,
        };
        self.act(cmd, cx);
    }
}

fn open_folder(dir: &PathBuf) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}
