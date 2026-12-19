//! `GsrPage.cpp`: a page panel centred on the screen with the tint accent on
//! top, a black label box to its left (title, icon, subtitle), buttons to
//! its right ("Back", …), an optional header widget (the Simple/Advanced
//! switch) and scrolling content with GSR's plain grey scrollbar.

use gpui_kit::base::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::Overlay;
use crate::theme::{self, Icon, rgba8};
use crate::widgets::{self, Ui};

pub struct SideButton {
    pub id: &'static str,
    pub label: &'static str,
    pub bg: Rgba,
    pub on_click: Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
}

impl Overlay {
    #[allow(clippy::too_many_arguments)]
    pub fn page_frame(&self, ui: Ui, window: &Window, top: &str, bottom: &str, icon: Icon, buttons: Vec<SideButton>, header: Option<AnyElement>, body: AnyElement) -> Div {
        let vp = window.viewport_size();
        let (pw, ph) = (ui.s.s(0.716), ui.s.s(0.7));
        let side = ui.s.s(16.0 / 9.0 / 10.0);
        let hspace = ui.s.s(16.0 / 9.0 / 50.0);
        let border = ui.s.s(0.004);
        let margin = ui.s.s(0.02);
        let x = px(((vp.width - pw) * 0.5 / px(1.0)).floor());
        let y = px(((vp.height - ph) * 0.5 / px(1.0)).floor());

        // The label box to the left.
        let text_margin = side * 0.085;
        let label = div()
            .absolute()
            .left(x - side - hspace)
            .top(y)
            .size(side)
            .bg(rgba8(0, 0, 0, 255))
            .rounded(ui.s.radius())
            .child(div().absolute().top(text_margin).w_full().flex().justify_center().child(widgets::title(ui, top.to_string())))
            .child(div().absolute().size_full().flex().items_center().justify_center().child(theme::icon(icon, side * 0.5, theme::white())))
            .child(div().absolute().bottom(text_margin).w_full().flex().justify_center().child(widgets::title(ui, bottom.to_string())));

        // Buttons to the right, one under another.
        let bh = ui.s.s(1.0 / 15.0);
        let mut right = v_flex().absolute().left(x + pw + hspace).top(y).gap(ui.s.s(0.015));
        for b in buttons {
            let outline = if b.bg == ui.c.tint { theme::white() } else { ui.c.tint };
            right = right.child(
                div()
                    .id(b.id)
                    .w(side)
                    .h(bh)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(b.bg)
                    .rounded(ui.s.radius_small())
                    .border(ui.s.s(0.003).max(px(1.0)))
                    .border_color(transparent_black())
                    .hover(move |s| s.border_color(outline))
                    .child(widgets::title(ui, b.label))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(b.on_click),
            );
        }

        // The panel with its scrolling content.
        let sb_w = ui.s.s(0.005);
        let sb_gap = ui.s.s(0.004);
        let scroll = &self.scroll;
        let thumb = {
            let bounds = scroll.bounds();
            let max = f32::from(scroll.max_offset().y);
            let h = f32::from(bounds.size.height);
            (max > 0.5 && h > 0.0).then(|| {
                let thumb_h = (h * (h / (h + max))).max(10.0);
                let at = (-f32::from(scroll.offset().y) / max).clamp(0.0, 1.0);
                (px(thumb_h), px((h - thumb_h) * at))
            })
        };
        let content = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(div().id("page-scroll").size_full().overflow_y_scroll().track_scroll(scroll).pr(sb_w + sb_gap).child(body))
            .when_some(thumb, |d, (th, ty)| d.child(div().absolute().right_0().top(ty).w(sb_w).h(th).bg(rgba8(200, 200, 200, 255))));
        let panel = widgets::accent_rect(ui, ui.c.page_bg, border).absolute().left(x).top(y).w(pw).h(ph).on_mouse_down(MouseButton::Left, |_, _, _| {}).child(
            v_flex()
                .size_full()
                .pt(border + margin)
                .pb(margin)
                .px(margin)
                .gap(ui.s.s(0.018))
                .when_some(header, |d, h| d.child(div().w_full().flex().justify_center().child(h)))
                .child(content),
        );

        div().absolute().size_full().child(label).child(panel).child(right)
    }
}
