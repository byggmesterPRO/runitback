//! The Instant Replay / Record / Livestream settings pages (`SettingsPage.cpp`),
//! with GSR's sections, labels, and Simple/Advanced visibility rules.

use std::rc::Rc;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::*;

use runitback_core::config::{AudioTrack, Config};

use crate::app::{Apply, DirTarget, Mode, Overlay, Page, Pick};
use crate::page::SideButton;
use crate::theme::{self, Icon, rgba8};
use crate::widgets::{self, Ui, field, gap, label};

/// GSR's `create_video_quality_box` labels differ for replay/stream.
fn quality_opts(mode: Mode) -> Vec<(String, String, bool)> {
    let cbr_rec = matches!(mode, Mode::Replay | Mode::Stream);
    vec![
        ("custom".into(), if cbr_rec { "Constant bitrate (Recommended)" } else { "Constant bitrate" }.into(), true),
        ("medium".into(), "Medium".into(), true),
        ("high".into(), "High".into(), true),
        ("very_high".into(), if cbr_rec { "Very high" } else { "Very high (Recommended)" }.into(), true),
        ("ultra".into(), "Ultra".into(), true),
    ]
}

pub fn opts(list: &[(&str, &str)]) -> Vec<(String, String, bool)> {
    list.iter().map(|(i, l)| (i.to_string(), l.to_string(), true)).collect()
}

/// Parses a number field and applies it, ignoring text that isn't one yet.
pub fn num(set: fn(&mut Config, u32), min: u32, max: u32) -> Apply {
    Rc::new(move |c, v| {
        if let Ok(n) = v.trim().parse::<u32>() {
            set(c, n.clamp(min, max));
        }
    })
}

/// GSR's `format_mebibytes`.
fn mib(bytes: f64) -> String {
    format!("{:.2}MB", bytes / 1024.0 / 1024.0)
}

impl Overlay {
    pub fn back_button(&self, cx: &mut Context<Self>) -> SideButton {
        SideButton { id: "back", label: "Back", bg: rgba8(38, 43, 47, 255), on_click: Box::new(cx.listener(|this, _, _, cx| this.go(Page::Front, cx))) }
    }

    /// GSR's "Simple view / Advanced view" header.
    fn view_switch(&self, ui: Ui, mode: Mode, cx: &mut Context<Self>) -> AnyElement {
        let adv = mode.opts(&mut self.cfg.write()).advanced_view;
        let items = [("simple", "Simple view".to_string()), ("advanced", "Advanced view".to_string())];
        let boxes = widgets::radio(ui, "view", &items, if adv { "advanced" } else { "simple" }, false)
            .into_iter()
            .map(|(id, b)| b.on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| mode.opts(c).advanced_view = id == "advanced"))))
            .collect();
        widgets::radio_row(ui, boxes, false).into_any_element()
    }

    pub fn settings_page(&mut self, ui: Ui, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let header = self.view_switch(ui, mode, cx);
        let mut sections: Vec<AnyElement> = vec![
            self.capture_section(ui, mode, window, cx).into_any_element(),
            self.audio_section(ui, mode, window, cx).into_any_element(),
            self.video_section(ui, mode, window, cx).into_any_element(),
        ];
        sections.extend(match mode {
            Mode::Replay => self.replay_sections(ui, window, cx),
            Mode::Record => self.record_sections(ui, window, cx),
            Mode::Stream => self.stream_sections(ui, window, cx),
        });
        let body = v_flex().w_full().gap(ui.s.s(0.018)).children(sections).into_any_element();
        let back = self.back_button(cx);
        self.page_frame(ui, window, mode.title(), "Settings", Icon::settings, vec![back], Some(header), body)
    }

    /// The "Capture" section; also used by the screenshot page's.
    pub fn area_options(&self, screenshot: bool) -> Vec<(String, String, bool)> {
        let _ = screenshot;
        let mut v = vec![("window".to_string(), "Window".to_string(), true), ("focused_monitor".into(), "Focused monitor".into(), true)];
        for m in &self.monitors {
            v.push((m.name.clone(), format!("Monitor {} ({}x{})", m.name.trim_start_matches(r"\\.\"), m.width, m.height), true));
        }
        v
    }

    fn capture_section(&mut self, ui: Ui, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let o = mode.opts(&mut self.cfg.write()).clone();
        let k = mode.key();
        let area = self.combo(ui, format!("{k}-area"), self.area_options(false), &o.record_area_option, px(0.0), Rc::new(move |this, v, _, cx| this.edit(cx, |c| mode.opts(c).record_area_option = v)), cx);
        let mut row = h_flex().gap(gap(ui)).items_end().child(field(ui, "Capture source:", area));
        if o.change_video_resolution {
            let w = widgets::entry_width(ui, 4.0);
            let we = self.entry(ui, &format!("{k}-vw"), w, move |c| mode.opts(&mut c.clone()).video_width.to_string(), false, num_mode(mode, |o, v| o.video_width = v, 5, 10000), window, cx);
            let he = self.entry(ui, &format!("{k}-vh"), w, move |c| mode.opts(&mut c.clone()).video_height.to_string(), false, num_mode(mode, |o, v| o.video_height = v, 5, 10000), window, cx);
            row = row.child(field(ui, "Video resolution limit:", h_flex().gap(gap(ui)).items_center().child(we).child(label(ui, "x")).child(he)));
        }
        let change = widgets::check(ui, format!("{k}-change-res"), "Change video resolution", o.change_video_resolution)
            .on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| mode.opts(c).change_video_resolution ^= true)));
        widgets::subsection(ui, Some("Capture"), v_flex().gap(gap(ui)).child(row).child(change), ui.c.panel_bg)
    }

    fn audio_section(&mut self, ui: Ui, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let o = mode.opts(&mut self.cfg.write()).clone();
        let adv = o.advanced_view;
        let add_track = widgets::button(ui, format!("{}-add-track", mode.key()), "Add audio track", ui.c.widget_bg).on_click(cx.listener(move |this, _, _, cx| {
            this.edit(cx, |c| mode.opts(c).audio_tracks_list.push(AudioTrack { audio_inputs: Vec::new(), ..Default::default() }))
        }));
        let mut list = v_flex().gap(gap(ui)).child(h_flex().child(add_track));
        for (i, t) in o.audio_tracks_list.iter().enumerate() {
            list = list.child(self.audio_track(ui, mode, i, t, adv, window, cx));
        }
        if adv {
            let codec = self.combo(
                ui,
                format!("{}-acodec", mode.key()),
                opts(&[("opus", "Opus (Recommended)"), ("aac", "AAC")]),
                &o.audio_codec,
                px(0.0),
                Rc::new(move |this, v, _, cx| this.edit(cx, |c| mode.opts(c).audio_codec = v)),
                cx,
            );
            list = list.child(h_flex().child(field(ui, "Audio codec:", codec)));
        }
        widgets::subsection(ui, Some("Audio"), list, ui.c.panel_bg)
    }

    #[allow(clippy::too_many_arguments)]
    fn audio_track(&mut self, ui: Ui, mode: Mode, i: usize, t: &AudioTrack, adv: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let k = format!("{}-track{i}", mode.key());
        let remove_track = div()
            .id(SharedString::from(format!("{k}-remove")))
            .p(ui.s.s(0.003))
            .hover(move |s| s.bg(ui.c.widget_bg))
            .child(theme::icon(Icon::cross, ui.line(ui.s.body()) * 0.8, theme::white()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.drop_entries(&format!("{}-track", mode.key()));
                this.edit(cx, |c| {
                    let l = &mut mode.opts(c).audio_tracks_list;
                    if i < l.len() {
                        l.remove(i);
                    }
                })
            }));
        let add = |this: &Self, id: &str, text: &'static str, input: &'static str, cx: &mut Context<Self>| {
            let _ = this;
            widgets::button(ui, SharedString::from(format!("{k}-{id}")), text, ui.c.widget_bg).on_click(cx.listener(move |this, _, _, cx| {
                this.refresh_audio(cx);
                let first_app = this.apps.first().map(|a| format!("app:{a}")).unwrap_or_else(|| "app:".into());
                let value = if input == "app" { first_app } else { input.to_string() };
                this.edit(cx, |c| {
                    if let Some(t) = mode.opts(c).audio_tracks_list.get_mut(i) {
                        t.audio_inputs.push(value);
                    }
                })
            }))
        };
        let mut buttons = h_flex().gap(gap(ui)).child(add(self, "add-out", "Add output device", "default_output", cx)).child(add(self, "add-in", "Add input device", "default_input", cx));
        if adv {
            buttons = buttons.child(add(self, "add-app", "Add application audio", "app", cx));
        }
        let mut body = v_flex()
            .gap(gap(ui))
            .child(h_flex().gap(gap(ui)).items_center().child(widgets::title(ui, format!("Audio track #{}", i + 1))).child(remove_track))
            .child(buttons);
        for (j, input) in t.audio_inputs.clone().into_iter().enumerate() {
            body = body.child(self.audio_input_row(ui, mode, i, j, &input, window, cx));
        }
        if adv {
            body = body.child(
                widgets::check(ui, format!("{k}-invert"), "Record audio from all applications except the selected ones", t.application_audio_invert).on_click(cx.listener(move |this, _, _, cx| {
                    this.edit(cx, |c| {
                        if let Some(t) = mode.opts(c).audio_tracks_list.get_mut(i) {
                            t.application_audio_invert ^= true;
                        }
                    })
                })),
            );
            let apply: Apply = Rc::new(move |c, v| {
                if let Some(t) = mode.opts(c).audio_tracks_list.get_mut(i) {
                    t.name = v.to_string();
                }
            });
            let name = self.entry(ui, &format!("{k}-name"), widgets::entry_width(ui, 20.0), move |c| mode.opts(&mut c.clone()).audio_tracks_list.get(i).map(|t| t.name.clone()).unwrap_or_default(), false, apply, window, cx);
            body = body.child(h_flex().gap(gap(ui)).items_center().child(label(ui, "Track title:")).child(name));
        }
        widgets::subsection(ui, None, body, rgba8(35, 40, 44, 255))
    }

    #[allow(clippy::too_many_arguments)]
    fn audio_input_row(&mut self, ui: Ui, mode: Mode, track: usize, j: usize, input: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let k = format!("{}-track{track}-in{j}", mode.key());
        let set: Rc<dyn Fn(&mut Config, String)> = Rc::new(move |c, v| {
            if let Some(slot) = mode.opts(c).audio_tracks_list.get_mut(track).and_then(|t| t.audio_inputs.get_mut(j)) {
                *slot = v;
            }
        });
        let pick = |set: Rc<dyn Fn(&mut Config, String)>| -> Pick { Rc::new(move |this, v, _, cx| this.edit(cx, |c| set(c, v))) };
        let (text, widget): (&str, AnyElement) = if let Some(exe) = input.strip_prefix("app:") {
            if exe.is_empty() || !self.apps.iter().any(|a| a == exe) {
                let s = set.clone();
                let apply: Apply = Rc::new(move |c, v| s(c, format!("app:{v}")));
                let exe = exe.to_string();
                ("Application:     ", self.entry(ui, &format!("{k}-custom"), widgets::entry_width(ui, 10.0), move |_| exe, false, apply, window, cx))
            } else {
                let mut o: Vec<(String, String, bool)> = self.apps.iter().map(|a| (format!("app:{a}"), a.clone(), true)).collect();
                o.push(("app:".into(), "Custom...".into(), true));
                ("Application:     ", self.combo(ui, k.clone(), o, input, px(0.0), pick(set.clone()), cx))
            }
        } else {
            let output = input == "default_output" || input.starts_with("device:out:");
            let o: Vec<(String, String, bool)> = self.devices.iter().filter(|d| d.2 == output).map(|d| (d.0.clone(), d.1.clone(), true)).collect();
            (if output { "Output device:" } else { "Input device:   " }, self.combo(ui, k.clone(), o, input, px(0.0), pick(set.clone()), cx))
        };
        let remove = div()
            .id(SharedString::from(format!("{k}-remove")))
            .p(ui.s.s(0.003))
            .hover(move |s| s.bg(ui.c.widget_bg))
            .child(theme::icon(Icon::trash, ui.line(ui.s.body()) * 0.8, theme::white()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.drop_entries(&format!("{}-track{track}-in", mode.key()));
                this.edit(cx, |c| {
                    if let Some(t) = mode.opts(c).audio_tracks_list.get_mut(track)
                        && j < t.audio_inputs.len()
                    {
                        t.audio_inputs.remove(j);
                    }
                })
            }));
        h_flex().gap(gap(ui)).items_center().child(label(ui, text)).child(widget).child(remove)
    }

    fn video_section(&mut self, ui: Ui, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let o = mode.opts(&mut self.cfg.write()).clone();
        let k = mode.key();
        let adv = o.advanced_view;
        let quality = self.combo(ui, format!("{k}-quality"), quality_opts(mode), &o.video_quality, px(0.0), Rc::new(move |this, v, _, cx| this.edit(cx, |c| mode.opts(c).video_quality = v)), cx);
        let mut row = h_flex().gap(gap(ui)).items_start().child(field(ui, "Video quality:", quality));
        if o.video_quality == "custom" {
            let e = self.entry(ui, &format!("{k}-bitrate"), widgets::entry_width(ui, 6.0), move |c| mode.opts(&mut c.clone()).video_bitrate.to_string(), false, num_mode(mode, |o, v| o.video_bitrate = v, 1, 500000), window, cx);
            row = row.child(field(ui, "Video bitrate (Kbps):", e));
        }
        if adv {
            let range = self.combo(ui, format!("{k}-range"), opts(&[("limited", "Limited"), ("full", "Full")]), &o.color_range, px(0.0), Rc::new(move |this, v, _, cx| this.edit(cx, |c| mode.opts(c).color_range = v)), cx);
            row = row.child(field(ui, "Color range:", range));
        }
        let mut body = v_flex().gap(gap(ui)).child(row);
        if adv {
            let enc = self.st.encoders.clone().unwrap_or_default();
            let mut codecs = vec![("auto".to_string(), "Auto (Recommended)".to_string(), true)];
            for (id, text) in [
                ("h264", "H264"),
                ("hevc", "HEVC"),
                ("hevc_10bit", "HEVC (10 bit, reduces banding)"),
                ("hevc_hdr", "HEVC (HDR)"),
                ("av1", "AV1"),
                ("av1_10bit", "AV1 (10 bit, reduces banding)"),
                ("av1_hdr", "AV1 (HDR)"),
                ("vp9", "VP9"),
                ("h264_software", "H264 Software Encoder (Slow, not recommended)"),
            ] {
                // GSR lists only what the system supports.
                if enc.pick(id).is_some() {
                    codecs.push((id.into(), text.into(), true));
                }
            }
            let codec = self.combo(ui, format!("{k}-codec"), codecs, &o.video_codec, px(0.0), Rc::new(move |this, v, _, cx| this.edit(cx, |c| mode.opts(c).video_codec = v)), cx);
            body = body.child(h_flex().child(field(ui, "Video codec:", codec)));
        }
        let fps = self.entry(ui, &format!("{k}-fps"), widgets::entry_width(ui, 3.0), move |c| mode.opts(&mut c.clone()).fps.to_string(), false, num_mode(mode, |o, v| o.fps = v, 1, 500), window, cx);
        let mut fps_row = h_flex().gap(gap(ui)).items_start().child(field(ui, "Frame rate:", fps));
        if adv {
            let m = self.combo(
                ui,
                format!("{k}-fpsmode"),
                opts(&[("auto", "Auto (Recommended)"), ("cfr", "Constant"), ("vfr", "Variable"), ("content", "Sync to content")]),
                &o.framerate_mode,
                px(0.0),
                Rc::new(move |this, v, _, cx| this.edit(cx, |c| mode.opts(c).framerate_mode = v)),
                cx,
            );
            fps_row = fps_row.child(field(ui, "Frame rate mode:", m));
        }
        let cursor = widgets::check(ui, format!("{k}-cursor"), "Record cursor", o.record_cursor).on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| mode.opts(c).record_cursor ^= true)));
        widgets::subsection(ui, Some("Video"), body.child(fps_row).child(cursor), ui.c.panel_bg)
    }

    /// "Directory to save …:" and its folder button (`DirectoryButton`).
    pub fn dir_field(&self, ui: Ui, text: &'static str, target: DirTarget, dir: std::path::PathBuf, back: Page, cx: &mut Context<Self>) -> Div {
        let shown = dir.to_string_lossy().into_owned();
        let b = widgets::button(ui, SharedString::from(format!("dir-{target:?}")), shown, ui.c.widget_bg).on_click(cx.listener(move |this, _, _, cx| {
            let path = if dir.exists() { dir.clone() } else { dirs_home() };
            this.go(Page::Chooser { target, path, selected: None, back: Box::new(back.clone()) }, cx);
        }));
        field(ui, text, h_flex().child(b))
    }

    /// GSR's organize-into-folders / name-after-application radio groups.
    pub fn yes_no_games(&self, ui: Ui, id: &'static str, text: &'static str, games: &'static str, value: &str, set: fn(&mut Config, String), cx: &mut Context<Self>) -> Div {
        let items = [("no", "No".to_string()), ("yes", "Yes".to_string()), ("yes_only_games", games.to_string())];
        let boxes = widgets::radio(ui, id, &items, value, false).into_iter().map(|(v, b)| b.on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| set(c, v.clone()))))).collect();
        field(ui, text, widgets::radio_row(ui, boxes, false))
    }

    pub fn checkbox(&self, ui: Ui, id: &'static str, text: &'static str, on: bool, flip: fn(&mut Config), cx: &mut Context<Self>) -> Stateful<Div> {
        widgets::check(ui, id, text, on).on_click(cx.listener(move |this, _, _, cx| this.edit(cx, flip)))
    }

    fn replay_sections(&mut self, ui: Ui, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = self.cfg.read().clone();
        let r = &c.replay;
        let adv = r.record_options.advanced_view;
        let container = self.combo(ui, "replay-container", opts(&[("mp4", "mp4"), ("mkv", "mkv"), ("flv", "flv"), ("mov", "mov")]), &r.container, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.replay.container = v)), cx);
        let time = self.entry(ui, "replay-time", widgets::entry_width(ui, 4.0), |c| c.replay.replay_time.to_string(), false, num(|c, v| c.replay.replay_time = v, 5, 86400), window, cx);
        let t = r.replay_time as u64;
        let time_text = format!("{:02}h:{:02}m:{:02}s", t / 3600, t / 60 % 60, t % 60);
        let mut file = v_flex().gap(gap(ui)).child(
            h_flex()
                .gap(gap(ui))
                .items_start()
                .child(self.dir_field(ui, "Directory to save replays:", DirTarget::Replay, r.save_directory.clone(), Page::Settings(Mode::Replay), cx))
                .child(field(ui, "Container:", container))
                .child(field(ui, "Replay duration in seconds:", h_flex().gap(gap(ui)).items_center().child(time).child(label(ui, time_text)))),
        );
        if r.record_options.video_quality == "custom" {
            let bytes = r.record_options.video_bitrate as f64 * 1000.0 / 8.0 * r.replay_time as f64;
            let place = if r.replay_storage == "ram" { "in RAM" } else { "on disk" };
            file = file.child(label(ui, format!("Estimated video max file size {place}: {}.", mib(bytes)))).child(label(ui, "Change video bitrate or replay duration to change file size."));
        }
        let mut out = vec![widgets::subsection(ui, Some("File info"), file, ui.c.panel_bg).into_any_element()];
        if adv {
            let storage_items = [("ram", "RAM".to_string()), ("disk", "Disk (Not recommended on SSDs)".to_string())];
            let storage = widgets::radio(ui, "replay-storage", &storage_items, &r.replay_storage, false)
                .into_iter()
                .map(|(v, b)| b.on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| c.replay.replay_storage = v.clone()))))
                .collect();
            let script = self.entry(ui, "replay-script", widgets::entry_width(ui, 30.0), |c| c.replay.custom_script.clone(), false, Rc::new(|c, v| c.replay.custom_script = v.to_string()), window, cx);
            let general = v_flex()
                .gap(gap(ui))
                .child(field(ui, "Where should temporary replay data be stored?", widgets::radio_row(ui, storage, false)))
                .child(widgets::separator(ui))
                .child(self.yes_no_games(ui, "replay-folders", "Organize videos into folders:", "Yes, but only for videos of games", &r.organize_into_folders, |c, v| c.replay.organize_into_folders = v, cx))
                .child(widgets::separator(ui))
                .child(self.yes_no_games(ui, "replay-name", "Name the video file after the captured application:", "Yes, but only for videos of games", &r.name_after_captured_application, |c, v| c.replay.name_after_captured_application = v, cx))
                .child(widgets::separator(ui))
                .child(self.checkbox(ui, "replay-restart", "Restart replay on save", r.restart_replay_on_save, |c| c.replay.restart_replay_on_save ^= true, cx))
                .child(self.checkbox(ui, "replay-suspend", "Suspend replay while recording", r.suspend_replay_while_recording, |c| c.replay.suspend_replay_while_recording ^= true, cx))
                .child(self.checkbox(ui, "replay-clipboard", "Save video to clipboard", r.save_video_to_clipboard, |c| c.replay.save_video_to_clipboard ^= true, cx))
                .child(field(ui, "Command to run on the saved video:", script));
            out.push(widgets::subsection(ui, Some("General"), general, ui.c.panel_bg).into_any_element());
        }
        let auto_items = [
            ("dont_turn_on_automatically", "Don't turn on replay automatically".to_string()),
            ("turn_on_at_system_startup", "Turn on replay when this program starts".to_string()),
            ("turn_on_at_game_launch", "Turn on replay when starting a game".to_string()),
        ];
        let auto = widgets::radio(ui, "replay-auto", &auto_items, &r.turn_on_replay_automatically_mode, true)
            .into_iter()
            .map(|(v, b)| b.on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| c.replay.turn_on_replay_automatically_mode = v.clone()))))
            .collect();
        out.push(
            widgets::subsection(
                ui,
                Some("Autostart"),
                v_flex()
                    .gap(gap(ui))
                    .child(widgets::radio_row(ui, auto, true))
                    .child(self.checkbox(ui, "replay-power", "Only turn on replay if a power supply is connected", r.only_start_replay_if_power_supply_connected, |c| c.replay.only_start_replay_if_power_supply_connected ^= true, cx)),
                ui.c.panel_bg,
            )
            .into_any_element(),
        );
        out.push(
            widgets::subsection(ui, Some("Replay indicator"), self.checkbox(ui, "replay-notify", "Show replay notifications", r.record_options.show_notifications, |c| c.replay.record_options.show_notifications ^= true, cx), ui.c.panel_bg)
                .into_any_element(),
        );
        out
    }

    fn record_sections(&mut self, ui: Ui, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = self.cfg.read().clone();
        let r = &c.record;
        let container = self.combo(ui, "record-container", opts(&[("mp4", "mp4"), ("mkv", "mkv"), ("flv", "flv"), ("mov", "mov")]), &r.container, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.record.container = v)), cx);
        let mut file = v_flex().gap(gap(ui)).child(
            h_flex()
                .gap(gap(ui))
                .items_start()
                .child(self.dir_field(ui, "Directory to save videos:", DirTarget::Record, r.save_directory.clone(), Page::Settings(Mode::Record), cx))
                .child(field(ui, "Container:", container)),
        );
        if r.record_options.video_quality == "custom" {
            let per_min = r.record_options.video_bitrate as f64 * 1000.0 / 8.0 * 60.0;
            file = file.child(label(ui, format!("Estimated video file size per minute (excluding audio): {}", mib(per_min))));
        }
        let mut out = vec![widgets::subsection(ui, Some("File info"), file, ui.c.panel_bg).into_any_element()];
        if r.record_options.advanced_view {
            let script = self.entry(ui, "record-script", widgets::entry_width(ui, 30.0), |c| c.record.custom_script.clone(), false, Rc::new(|c, v| c.record.custom_script = v.to_string()), window, cx);
            let general = v_flex()
                .gap(gap(ui))
                .child(self.yes_no_games(ui, "record-folders", "Organize videos into folders:", "Yes, but only for videos of games", &r.organize_into_folders, |c, v| c.record.organize_into_folders = v, cx))
                .child(widgets::separator(ui))
                .child(self.yes_no_games(ui, "record-name", "Name the video file after the captured application:", "Yes, but only for videos of games", &r.name_after_captured_application, |c, v| c.record.name_after_captured_application = v, cx))
                .child(widgets::separator(ui))
                .child(self.checkbox(ui, "record-clipboard", "Save video to clipboard", r.save_video_to_clipboard, |c| c.record.save_video_to_clipboard ^= true, cx))
                .child(field(ui, "Command to run on the saved video:", script));
            out.push(widgets::subsection(ui, Some("General"), general, ui.c.panel_bg).into_any_element());
        }
        out.push(
            widgets::subsection(ui, Some("Recording indicator"), self.checkbox(ui, "record-notify", "Show recording notifications", r.record_options.show_notifications, |c| c.record.record_options.show_notifications ^= true, cx), ui.c.panel_bg)
                .into_any_element(),
        );
        out
    }

    fn stream_sections(&mut self, ui: Ui, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = self.cfg.read().clone();
        let s = &c.streaming;
        let services = opts(&[("twitch", "Twitch"), ("youtube", "YouTube"), ("rumble", "Rumble"), ("kick", "Kick"), ("whip", "WHIP"), ("custom", "Custom")]);
        let service = self.combo(ui, "stream-service", services, &s.streaming_service, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.streaming.streaming_service = v)), cx);
        let mut row = h_flex().gap(gap(ui)).items_start().child(field(ui, "Stream service:", service));
        let key_w = widgets::entry_width(ui, 20.0);
        let text = |this: &mut Self, id: &str, title: &'static str, get: fn(&Config) -> String, set: fn(&mut Config, &str), masked: bool, window: &mut Window, cx: &mut Context<Self>| {
            let e = this.entry(ui, id, key_w, get, masked, Rc::new(set), window, cx);
            field(ui, title, e)
        };
        match s.streaming_service.as_str() {
            "youtube" => row = row.child(text(self, "yt-key", "Stream key:", |c| c.streaming.youtube_key.clone(), |c, v| c.streaming.youtube_key = v.into(), true, window, cx)),
            "rumble" => row = row.child(text(self, "rumble-key", "Stream key:", |c| c.streaming.rumble_key.clone(), |c, v| c.streaming.rumble_key = v.into(), true, window, cx)),
            "kick" => {
                row = row
                    .child(text(self, "kick-url", "Stream URL:", |c| c.streaming.kick_url.clone(), |c, v| c.streaming.kick_url = v.into(), false, window, cx))
                    .child(text(self, "kick-key", "Stream key:", |c| c.streaming.kick_key.clone(), |c, v| c.streaming.kick_key = v.into(), true, window, cx))
            }
            "whip" => {
                row = row
                    .child(text(self, "whip-url", "Stream URL:", |c| c.streaming.whip_url.clone(), |c, v| c.streaming.whip_url = v.into(), false, window, cx))
                    .child(text(self, "whip-token", "Bearer token (optional):", |c| c.streaming.whip_bearer_token.clone(), |c, v| c.streaming.whip_bearer_token = v.into(), true, window, cx))
            }
            "custom" => {
                let container = self.combo(ui, "stream-container", opts(&[("mp4", "mp4"), ("flv", "flv"), ("ts", "ts"), ("m3u8", "m3u8")]), &s.custom_container, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.streaming.custom_container = v)), cx);
                row = row
                    .child(text(self, "custom-url", "Stream URL:", |c| c.streaming.custom_url.clone(), |c, v| c.streaming.custom_url = v.into(), false, window, cx))
                    .child(text(self, "custom-key", "Stream key:", |c| c.streaming.custom_key.clone(), |c, v| c.streaming.custom_key = v.into(), true, window, cx))
                    .child(field(ui, "Container:", container))
            }
            _ => row = row.child(text(self, "twitch-key", "Stream key:", |c| c.streaming.twitch_key.clone(), |c, v| c.streaming.twitch_key = v.into(), true, window, cx)),
        }
        vec![
            widgets::subsection(ui, Some("Streaming info"), row, ui.c.panel_bg).into_any_element(),
            widgets::subsection(ui, Some("Streaming indicator"), self.checkbox(ui, "stream-notify", "Show streaming notifications", s.record_options.show_notifications, |c| c.streaming.record_options.show_notifications ^= true, cx), ui.c.panel_bg)
                .into_any_element(),
        ]
    }
}

/// A number field on the current mode's record options.
fn num_mode(mode: Mode, set: fn(&mut runitback_core::config::RecordOptions, u32), min: u32, max: u32) -> Apply {
    Rc::new(move |c, v| {
        if let Ok(n) = v.trim().parse::<u32>() {
            set(mode.opts(c), n.clamp(min, max));
        }
    })
}

fn dirs_home() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE").map(Into::into).unwrap_or_else(|| "C:\\".into())
}
