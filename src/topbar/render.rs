use std::collections::HashMap;
use std::time::Instant;

use gpui::{
    div, prelude::*, px, AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, Render,
    Window,
};

use super::{TopBar, BAR_HEIGHT};

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !window.is_window_hovered() && self.hovered.is_some() {
            self.hovered = None;
        }

        let mut elements: HashMap<&'static str, AnyElement> = HashMap::new();
        elements.insert("arch", self.render_arch(cx));
        elements.insert("appmenu", self.render_appmenu(cx));
        elements.insert("workspaces", self.render_workspaces(cx));
        elements.insert("language", self.render_language(cx));
        elements.insert("network", self.render_network(cx));
        elements.insert("tray", self.render_tray(cx));
        elements.insert("quickfiles", self.render_quickfiles(cx));
        elements.insert("updates", self.render_updates(cx));
        elements.insert("audio", self.render_audio(cx));
        elements.insert("bluetooth", self.render_bluetooth(cx));
        elements.insert("battery", self.render_battery(cx));
        elements.insert("hardware", self.render_hardware(cx));
        elements.insert("clock", self.render_clock(cx));
        elements.insert("exit", self.render_exit(cx));
        self.render_tool_pills(&mut elements, cx);

        let element_padding = self.config.element_padding.max(0.0);
        let build_row = |names: &[String], elements: &mut HashMap<&'static str, AnyElement>| {
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(element_padding));
            for name in names {
                if let Some(el) = elements.remove(name.as_str()) {
                    row = row.child(el);
                }
            }
            row
        };

        let left_row = build_row(&self.config.layout.left, &mut elements);
        let center_row = build_row(&self.config.layout.center, &mut elements);
        let right_row = build_row(&self.config.layout.right, &mut elements);

        let bar = cx.entity();
        let swipe_handlers = gpui::canvas(
            |_, _, _| (),
            move |_, _, window, _| Self::register_swipe_handlers(window, bar),
        )
        .absolute()
        .size_full();

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(BAR_HEIGHT))
            .pl(px(10.))
            .pr(px(4.))
            .bg(crate::config::theme_color())
            .font_family("Fira Sans")
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(crate::config::text_color())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.swipe_start = Some((
                        event.position.x.as_f32(),
                        event.position.y.as_f32(),
                        Instant::now(),
                    ));
                    this.swipe_target = None;
                }),
            )
            .child(swipe_handlers)
            .child(left_row)
            .child(center_row)
            .child(right_row)
    }
}
