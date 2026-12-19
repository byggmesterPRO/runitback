//! The global settings page (`GlobalSettingsPage.cpp`) and the directory
//! chooser (`FileChooser.cpp`), which GSR draws inside the overlay rather
//! than as a system dialog.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{DirTarget, Mode, Overlay, Page, Slot};
use crate::page::SideButton;
use crate::settings::opts;
use crate::theme::{self, Icon, rgba8};
use crate::widgets::{self, Ui, field, gap, label};

impl Overlay {
    pub fn global_page(&mut self, ui: Ui, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = self.cfg.read().clone();

        let open = |id: &'static str, text: &'static str, page: Page, cx: &mut Context<Self>| widgets::button(ui, id, text, ui.c.widget_bg).on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)));
        let other = h_flex()
            .gap(gap(ui))
            .child(open("g-replay", "Instant Replay", Page::Settings(Mode::Replay), cx))
            .child(open("g-record", "Record", Page::Settings(Mode::Record), cx))
            .child(open("g-stream", "Livestream", Page::Settings(Mode::Stream), cx))
            .child(open("g-shot", "Screenshot", Page::Screenshot, cx));

        let accent = self.combo(ui, "g-accent", opts(&[("amd", "Red"), ("nvidia", "Green"), ("intel", "Blue")]), &accent_id(&c.main.tint_color, self.tint_vendor()), px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.main.tint_color = v)), cx);
        let appearance = v_flex()
            .gap(gap(ui))
            .child(h_flex().child(field(ui, "Accent color", accent)))
            .child(self.checkbox(ui, "g-rounded", "Use rounded corners", c.main.rounded_corners, |c| c.main.rounded_corners ^= true, cx));

        let startup_items = [("start_on_system_startup", "Yes".to_string()), ("dont_start_on_system_startup", "No".to_string())];
        let startup = widgets::radio(ui, "g-startup", &startup_items, if self.startup_enabled { "start_on_system_startup" } else { "dont_start_on_system_startup" }, false)
            .into_iter()
            .map(|(v, b)| {
                b.on_click(cx.listener(move |this, _, _, cx| {
                    let on = v == "start_on_system_startup";
                    match crate::startup::set(on) {
                        Ok(()) => this.startup_enabled = on,
                        Err(e) => crate::notify(runitback_core::Notice::Error(if on { format!("Failed to add {} to system startup: {e}", runitback_core::APP_NAME) } else { format!("Failed to remove {} from system startup: {e}", runitback_core::APP_NAME) })),
                    }
                    cx.notify();
                }))
            })
            .collect();

        let speed = self.combo(ui, "g-speed", opts(&[("slow", "Slow"), ("normal", "Normal"), ("fast", "Fast")]), &c.main.notification_speed, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.main.notification_speed = v)), cx);
        let exit = widgets::button(ui, "g-exit", "Exit program", ui.c.widget_bg).on_click(cx.listener(|this, _, _, cx| {
            this.ctl.shutdown();
            cx.quit();
        }));
        let perf = self.combo(
            ui,
            "g-perf",
            opts(&[("auto", "Auto (low-end PC when recording on the CPU)"), ("low", "Low-end PC (720p, 30 fps)"), ("normal", "Normal")]),
            &c.main.performance_mode,
            px(0.0),
            Rc::new(|this, v, _, cx| this.edit(cx, |c| c.main.performance_mode = v)),
            cx,
        );
        let general = v_flex()
            .gap(gap(ui))
            .child(h_flex().gap(ui.s.s(0.02)).child(field(ui, "Notification speed:", speed)))
            .child(h_flex().gap(ui.s.s(0.02)).child(field(ui, "Performance:", perf)))
            .child(self.checkbox(ui, "g-meta", "Exclude personal metadata from the video (such as audio track title)", c.main.exclude_metadata, |c| c.main.exclude_metadata ^= true, cx))
            .child(self.checkbox(ui, "g-tray", "Show system tray icon", c.main.show_tray_icon, |c| c.main.show_tray_icon ^= true, cx))
            .child(self.checkbox(ui, "g-capture", "Hide this menu and notifications from recordings, screenshots and screen sharing", c.main.hide_ui_from_capture, |c| c.main.hide_ui_from_capture ^= true, cx))
            .child(widgets::separator(ui))
            .child(h_flex().child(exit));

        let enable_items = [("enable_hotkeys", "Yes".to_string()), ("disable_hotkeys", "No".to_string())];
        let enable = widgets::radio(ui, "g-hotkeys", &enable_items, &c.main.hotkeys_enable_option, false)
            .into_iter()
            .map(|(v, b)| b.on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |c| c.main.hotkeys_enable_option = v.clone()))))
            .collect();
        let taken = self.st.encoders.is_some().then(|| crate::hotkeys_taken()).unwrap_or_default();
        let mut hotkeys = v_flex().gap(gap(ui)).child(field(ui, "Enable keyboard hotkeys?", widgets::radio_row(ui, enable, false)));
        for (slot, text, _) in Slot::ALL {
            let key = slot.get(&c);
            let shown = key.map(|h| h.to_string()).unwrap_or_default();
            let clash = key.is_some_and(|k| taken.contains(&k));
            let b = widgets::button(ui, SharedString::from(format!("hk-{slot:?}")), if shown.is_empty() { " ".to_string() } else { shown }, ui.c.widget_bg)
                .min_w(widgets::entry_width(ui, 8.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| this.start_hotkey(slot, window, cx)));
            hotkeys = hotkeys.child(
                h_flex()
                    .gap(gap(ui))
                    .items_center()
                    .child(label(ui, text))
                    .child(b)
                    .when(clash, |d| d.child(div().text_size(ui.s.body()).text_color(rgba8(255, 80, 80, 255)).child("Used by another program"))),
            );
        }
        let clear = widgets::button(ui, "g-clear", "Clear hotkeys", ui.c.widget_bg).on_click(cx.listener(|this, _, _, cx| this.edit(cx, |c| c.clear_hotkeys())));
        let reset = widgets::button(ui, "g-reset", "Reset hotkeys to default", ui.c.widget_bg).on_click(cx.listener(|this, _, _, cx| this.edit(cx, |c| c.reset_hotkeys())));
        hotkeys = hotkeys.child(h_flex().gap(gap(ui)).child(clear).child(reset)).child(label(ui, "Press ESC to go back to the previous page/close the UI."));

        let vendor = self.st.encoders.as_ref().and_then(|e| e.pick("auto")).map(|e| e.vendor()).unwrap_or("Unknown");
        let mut info = v_flex()
            .gap(gap(ui))
            .child(label(ui, format!("{} version: {}", runitback_core::APP_NAME, env!("CARGO_PKG_VERSION"))))
            .child(label(ui, format!("GPU vendor: {vendor}")))
            .child(self.checkbox(ui, "g-autoupdate", "Install updates automatically when RunItBack starts (each update is checked against GitHub's record of the release first)", c.main.auto_update, |c| c.main.auto_update ^= true, cx));
        if let Some(v) = crate::update::pending() {
            let install = widgets::button(ui, "g-update", format!("Install update {v}"), ui.c.widget_bg).on_click(cx.listener(|this, _, _, _| crate::update::install_now(this.ctl.clone(), this.status.clone())));
            info = info.child(h_flex().child(install));
        }

        let body = v_flex()
            .w_full()
            .gap(ui.s.s(0.018))
            .child(widgets::subsection(ui, Some("Other settings"), other, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("Appearance"), appearance, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("Startup"), field(ui, "Start program on system startup?", widgets::radio_row(ui, startup, false)), ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("General"), general, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("Keyboard hotkeys"), hotkeys, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("Application info"), info, ui.c.panel_bg))
            .into_any_element();
        let back = self.back_button(cx);
        let _ = window;
        self.page_frame(ui, window, "Global", "Settings", Icon::settings, vec![back], None, body)
    }

    /// GSR's file chooser, for directories: the current folder's
    /// subfolders as tiles; click selects, double-click opens; "Save" takes
    /// the selected folder (or the current one).
    #[allow(clippy::too_many_arguments)]
    pub fn chooser_page(&mut self, ui: Ui, target: DirTarget, path: PathBuf, selected: Option<PathBuf>, back: Page, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&path)
            .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect())
            .unwrap_or_default();
        dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        if path.parent().is_none() {
            // At a drive root, offer the other drives too.
            dirs.extend(('C'..='Z').map(|d| PathBuf::from(format!("{d}:\\"))).filter(|d| d.exists() && *d != path));
        }

        let up_size = ui.line(ui.s.body()) + ui.s.text_padding().1 * 2.0;
        let up_target = path.parent().map(|p| p.to_path_buf());
        let (b1, b2) = (back.clone(), back.clone());
        let up = div()
            .id("chooser-up")
            .size(up_size)
            .flex()
            .items_center()
            .justify_center()
            .bg(ui.c.widget_bg)
            .hover(move |s| s.bg(ui.c.tint))
            .child(theme::icon(Icon::up_arrow, up_size * 0.6, theme::white()))
            .when_some(up_target, |d, up| d.on_click(cx.listener(move |this, _, _, cx| this.go(Page::Chooser { target, path: up.clone(), selected: None, back: Box::new(b1.clone()) }, cx))));
        let top = h_flex().gap(gap(ui)).items_center().child(up).child(widgets::entry_box(ui, false, ui.s.s(0.6)).child(path.to_string_lossy().into_owned()));

        let tile = ui.s.s(0.09);
        let mut grid = h_flex().flex_wrap().gap(gap(ui));
        for d in dirs {
            let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.to_string_lossy().into_owned());
            let on = selected.as_ref() == Some(&d);
            let back = b2.clone();
            let id = SharedString::from(format!("dir-{}", d.display()));
            grid = grid.child(
                v_flex()
                    .id(id)
                    .w(tile)
                    .p(ui.s.s(0.004))
                    .items_center()
                    .gap(ui.s.s(0.004))
                    .border(ui.border())
                    .border_color(if on { ui.c.tint.into() } else { Hsla::transparent_black() })
                    .when(on, |e| e.bg(ui.c.widget_bg))
                    .hover(move |s| s.bg(ui.c.widget_bg))
                    .child(theme::icon(Icon::folder, tile * 0.5, theme::white()))
                    .child(div().w_full().text_size(ui.s.body()).text_center().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        let next = if ev.click_count() >= 2 {
                            Page::Chooser { target, path: d.clone(), selected: None, back: Box::new(back.clone()) }
                        } else {
                            Page::Chooser { target, path: path_of(&this.page), selected: Some(d.clone()), back: Box::new(back.clone()) }
                        };
                        this.page = next;
                        cx.notify();
                    })),
            );
        }
        let body = v_flex().w_full().gap(ui.s.s(0.018)).child(top).child(grid).into_any_element();

        let chosen = selected.unwrap_or_else(|| path.clone());
        let back_page = back.clone();
        let save = SideButton {
            id: "chooser-save",
            label: "Save",
            bg: ui.c.tint,
            on_click: Box::new(cx.listener(move |this, _, _, cx| {
                let dir = chosen.clone();
                this.edit(cx, |c| match target {
                    DirTarget::Replay => c.replay.save_directory = dir,
                    DirTarget::Record => c.record.save_directory = dir,
                    DirTarget::Screenshot => c.screenshot.save_directory = dir,
                });
                this.go(back_page.clone(), cx);
            })),
        };
        let cancel = SideButton { id: "chooser-cancel", label: "Cancel", bg: ui.c.page_bg, on_click: Box::new(cx.listener(move |this, _, _, cx| this.go(back.clone(), cx))) };
        let _ = rgba8;
        self.page_frame(ui, window, "File", "Settings", Icon::folder, vec![save, cancel], None, body)
    }
}

fn path_of(page: &Page) -> PathBuf {
    match page {
        Page::Chooser { path, .. } => path.clone(),
        _ => PathBuf::new(),
    }
}

/// The accent menu's id for the current tint ("" means the GPU vendor's).
fn accent_id(setting: &str, vendor: Option<&str>) -> String {
    if setting.is_empty() { vendor.unwrap_or("amd").to_string() } else { setting.to_string() }
}
