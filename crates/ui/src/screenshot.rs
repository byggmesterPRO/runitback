//! The screenshot settings page (`ScreenshotSettingsPage.cpp`).

use std::rc::Rc;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::*;

use crate::app::{DirTarget, Overlay, Page};
use crate::settings::{num, opts};
use crate::theme::Icon;
use crate::widgets::{self, Ui, field, gap, label};

impl Overlay {
    pub fn screenshot_page(&mut self, ui: Ui, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = self.cfg.read().clone();
        let s = &c.screenshot;

        let area = self.combo(ui, "shot-area", self.area_options(true), &s.record_area_option, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.screenshot.record_area_option = v)), cx);
        let mut row = h_flex().gap(gap(ui)).items_end().child(field(ui, "Capture source:", area));
        if s.change_image_resolution {
            let w = widgets::entry_width(ui, 4.0);
            let we = self.entry(ui, "shot-w", w, |c| c.screenshot.image_width.to_string(), false, num(|c, v| c.screenshot.image_width = v, 5, 10000), window, cx);
            let he = self.entry(ui, "shot-h", w, |c| c.screenshot.image_height.to_string(), false, num(|c, v| c.screenshot.image_height = v, 5, 10000), window, cx);
            row = row.child(field(ui, "Image resolution limit:", h_flex().gap(gap(ui)).items_center().child(we).child(label(ui, "x")).child(he)));
        }
        let capture = v_flex().gap(gap(ui)).child(row).child(self.checkbox(ui, "shot-change", "Change image resolution", s.change_image_resolution, |c| c.screenshot.change_image_resolution ^= true, cx));

        let quality = self.combo(
            ui,
            "shot-quality",
            opts(&[("medium", "Medium"), ("high", "High"), ("very_high", "Very high (Recommended)"), ("ultra", "Ultra")]),
            &s.image_quality,
            px(0.0),
            Rc::new(|this, v, _, cx| this.edit(cx, |c| c.screenshot.image_quality = v)),
            cx,
        );
        let image = v_flex().gap(gap(ui)).child(h_flex().child(field(ui, "Image quality:", quality))).child(self.checkbox(ui, "shot-cursor", "Record cursor", s.record_cursor, |c| c.screenshot.record_cursor ^= true, cx));

        let format = self.combo(ui, "shot-format", opts(&[("jpg", "jpg"), ("png", "png")]), &s.image_format, px(0.0), Rc::new(|this, v, _, cx| this.edit(cx, |c| c.screenshot.image_format = v)), cx);
        let file = h_flex()
            .gap(gap(ui))
            .items_start()
            .child(self.dir_field(ui, "Directory to save screenshots:", DirTarget::Screenshot, s.save_directory.clone(), Page::Screenshot, cx))
            .child(field(ui, "Image format:", format));

        let script = self.entry(ui, "shot-script", widgets::entry_width(ui, 30.0), |c| c.screenshot.custom_script.clone(), false, Rc::new(|c, v| c.screenshot.custom_script = v.to_string()), window, cx);
        let general = v_flex()
            .gap(gap(ui))
            .child(self.yes_no_games(ui, "shot-folders", "Organize screenshots into folders:", "Yes, but only for screenshots of games", &s.organize_into_folders, |c, v| c.screenshot.organize_into_folders = v, cx))
            .child(widgets::separator(ui))
            .child(self.yes_no_games(ui, "shot-name", "Name the screenshot file after the captured application:", "Yes, but only for screenshots of games", &s.name_after_captured_application, |c, v| c.screenshot.name_after_captured_application = v, cx))
            .child(widgets::separator(ui))
            .child(self.checkbox(ui, "shot-clipboard", "Save screenshot to clipboard", s.save_screenshot_to_clipboard, |c| c.screenshot.save_screenshot_to_clipboard ^= true, cx))
            .child(self.checkbox(ui, "shot-disk", "Save screenshot to disk", s.save_screenshot_to_disk, |c| c.screenshot.save_screenshot_to_disk ^= true, cx))
            .child(field(ui, "Command to open the screenshot with:", script));

        let body = v_flex()
            .w_full()
            .gap(ui.s.s(0.018))
            .child(widgets::subsection(ui, Some("Capture"), capture, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("Image"), image, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("File info"), file, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("General"), general, ui.c.panel_bg))
            .child(widgets::subsection(ui, Some("Screenshot indicator"), self.checkbox(ui, "shot-notify", "Show screenshot notifications", s.show_notifications, |c| c.screenshot.show_notifications ^= true, cx), ui.c.panel_bg))
            .into_any_element();
        let back = self.back_button(cx);
        self.page_frame(ui, window, "Screenshot", "Settings", Icon::screenshot, vec![back], None, body)
    }
}
