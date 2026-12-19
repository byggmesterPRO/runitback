//! gpu-screen-recorder-ui's widgets (`src/gui/*.cpp`), drawn with GPUI
//! elements. Each returns an element; the pages attach the handlers.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Colors, Icon, Scale, rgba8, with_alpha};

#[derive(Clone, Copy)]
pub struct Ui {
    pub s: Scale,
    pub c: Colors,
}

impl Ui {
    /// `max(1, 0.0015·h)`: outlines of buttons, combo boxes and entries.
    pub fn border(&self) -> Pixels {
        self.s.p((0.0015 * self.s.h).max(1.0))
    }

    /// Line height for a font size (GSR measures text bounds; this matches them).
    pub fn line(&self, size: Pixels) -> Pixels {
        size * 1.25
    }
}

/// `draw_rectangle_with_top_accent`: a filled rectangle with a tint band on top.
pub fn accent_rect(ui: Ui, bg: Rgba, accent: Pixels) -> Div {
    div().bg(bg).rounded(ui.s.radius()).overflow_hidden().child(div().absolute().top_0().left_0().w_full().h(accent).bg(ui.c.tint))
}

/// A body-font label.
pub fn label(ui: Ui, text: impl Into<SharedString>) -> Div {
    div().text_size(ui.s.body()).line_height(ui.line(ui.s.body())).text_color(ui.c.text).whitespace_nowrap().child(text.into())
}

/// A title-font (bold) label.
pub fn title(ui: Ui, text: impl Into<SharedString>) -> Div {
    div().text_size(ui.s.title()).line_height(ui.line(ui.s.title())).font_weight(FontWeight::BOLD).text_color(ui.c.text).whitespace_nowrap().child(text.into())
}

/// `Button`: a rectangle with centred text; the tint outlines it on hover
/// (white when the button itself is tint-coloured).
pub fn button(ui: Ui, id: impl Into<ElementId>, text: impl Into<SharedString>, bg: Rgba) -> Stateful<Div> {
    let (ph, pv) = ui.s.text_padding();
    let outline = if bg == ui.c.tint { theme::white() } else { ui.c.tint };
    h_flex()
        .id(id)
        .px(ph)
        .py(pv)
        .justify_center()
        .items_center()
        .bg(bg)
        .rounded(ui.s.radius_small())
        .border(ui.border())
        .border_color(transparent_black())
        .hover(move |s| s.border_color(outline))
        .text_size(ui.s.body())
        .line_height(ui.line(ui.s.body()))
        .text_color(ui.c.text)
        .whitespace_nowrap()
        .child(text.into())
}

/// `CheckBox`: GSR's toggle switch (a pill and a sliding circle, both from
/// its PNGs) and the label.
pub fn check(ui: Ui, id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let h = ui.line(ui.s.body());
    let w = h * theme::aspect(Icon::checkbox_background);
    let off_bg = theme::darken(ui.c.panel_bg, 0.6);
    let on_bg = theme::darken(ui.c.tint, 0.6);
    let switch = div()
        .relative()
        .w(w)
        .h(h)
        .flex_none()
        .child(theme::icon(Icon::checkbox_background, h, if on { on_bg } else { off_bg }))
        .child(div().absolute().top_0().left(if on { w - h } else { px(0.0) }).child(theme::icon(Icon::checkbox_circle, h, ui.c.tint)));
    h_flex().id(id).gap(ui.s.s(0.005)).items_center().cursor_pointer().child(switch).child(label(ui, text))
}

/// `RadioButton`: boxes in a row or column, the selected one filled with the tint.
pub fn radio(ui: Ui, id: &'static str, items: &[(&str, String)], selected: &str, vertical: bool) -> Vec<(String, Stateful<Div>)> {
    let (ph, pv) = ui.s.text_padding();
    items
        .iter()
        .enumerate()
        .map(|(i, (key, text))| {
            let on = *key == selected;
            let outline = if on { theme::white() } else { ui.c.tint };
            let b = div()
                .id((id, i))
                .px(ph)
                .py(pv)
                .when(vertical, |d| d.flex_none())
                .bg(if on { ui.c.tint } else { ui.c.widget_bg })
                .rounded(ui.s.radius_small())
                .border(ui.border())
                .border_color(transparent_black())
                .hover(move |s| s.border_color(outline))
                .text_size(ui.s.body())
                .line_height(ui.line(ui.s.body()))
                .text_color(ui.c.text)
                .whitespace_nowrap()
                .child(text.clone());
            (key.to_string(), b)
        })
        .collect()
}

/// Lays out radio boxes as GSR's `RadioButton` does.
pub fn radio_row(ui: Ui, boxes: Vec<Stateful<Div>>, vertical: bool) -> Div {
    let gap = ui.s.s(0.007);
    if vertical { v_flex().items_start().gap(gap).children(boxes) } else { h_flex().gap(gap).children(boxes) }
}

/// `Subsection`: a panel with an optional bold title and 0.012/0.015·h margins.
pub fn subsection(ui: Ui, heading: Option<&str>, body: impl IntoElement, bg: Rgba) -> Div {
    v_flex()
        .w_full()
        .bg(bg)
        .rounded(ui.s.radius())
        .pt(ui.s.s(0.012))
        .pb(ui.s.s(0.012))
        .px(ui.s.s(0.015))
        .gap(ui.s.s(0.010))
        .when_some(heading.filter(|t| !t.is_empty()), |d, t| d.child(title(ui, t.to_string())))
        .child(body)
}

/// `LineSeparator`.
pub fn separator(ui: Ui) -> Div {
    div().w_full().h(ui.s.p((0.001 * ui.s.h).max(1.0))).bg(ui.c.page_bg)
}

/// `List` spacing (0.009·h unless set).
pub fn gap(ui: Ui) -> Pixels {
    ui.s.s(0.009)
}

/// A vertical "Label:" over a widget, as most settings are laid out.
pub fn field(ui: Ui, text: impl Into<SharedString>, widget: impl IntoElement) -> Div {
    v_flex().gap(gap(ui)).child(label(ui, text)).child(widget)
}

/// `ComboBox`'s closed face: the selected item, a faint arrow on the right.
pub fn combo_face(ui: Ui, id: impl Into<ElementId>, text: impl Into<SharedString>, min_w: Pixels) -> Stateful<Div> {
    let (ph, pv) = ui.s.text_padding();
    let arrow_h = ui.line(ui.s.body()) * 0.5;
    h_flex()
        .id(id)
        .min_w(min_w)
        .px(ph)
        .py(pv)
        .gap(ph * 2.0)
        .justify_between()
        .items_center()
        .bg(ui.c.widget_bg)
        .rounded(ui.s.radius_small())
        .border(ui.border())
        .border_color(transparent_black())
        .hover(move |s| s.border_color(ui.c.tint))
        .text_size(ui.s.body())
        .line_height(ui.line(ui.s.body()))
        .text_color(ui.c.text)
        .whitespace_nowrap()
        .child(text.into())
        .child(theme::icon(Icon::combobox_arrow, arrow_h, rgba8(255, 255, 255, 30)))
}

/// The open combo list: black, the hovered item filled with the tint.
pub fn combo_list(ui: Ui, min_w: Pixels, items: Vec<(SharedString, bool, Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>)>) -> Div {
    let (ph, pv) = ui.s.text_padding();
    let row_h = ui.line(ui.s.body()) + pv * 2.0;
    let mut list = v_flex().id("combo-scroll").min_w(min_w).max_h(row_h * 10.0).overflow_y_scroll().bg(rgba8(0, 0, 0, 255)).rounded(ui.s.radius_small());
    for (i, (text, enabled, on_click)) in items.into_iter().enumerate() {
        let row = div().id(("combo-item", i)).px(ph).py(pv).text_size(ui.s.body()).line_height(ui.line(ui.s.body())).whitespace_nowrap();
        let row = if enabled { row.text_color(ui.c.text).hover(move |s| s.bg(ui.c.tint)).on_click(on_click) } else { row.text_color(with_alpha(ui.c.text, 80)) };
        list = list.child(row.child(text));
    }
    div().occlude().child(list)
}

/// `Entry`: translucent black, opaque with a tint outline when focused.
pub fn entry_box(ui: Ui, focused: bool, width: Pixels) -> Div {
    let (_, pv) = ui.s.text_padding();
    h_flex()
        .w(width)
        .h(ui.line(ui.s.body()) + pv * 2.0)
        .overflow_hidden()
        .items_center()
        .bg(if focused { rgba8(0, 0, 0, 255) } else { ui.c.widget_bg })
        .rounded(ui.s.radius_small())
        .border(ui.border())
        .border_color(if focused { ui.c.tint.into() } else { Hsla::transparent_black() })
        .text_size(ui.s.body())
        .line_height(ui.line(ui.s.body()))
        .text_color(ui.c.text)
}

/// An entry `chars` characters wide, as GSR sizes them (2·font size per char).
pub fn entry_width(ui: Ui, chars: f32) -> Pixels {
    ui.s.body() * chars * 0.75 + px(20.0)
}
