use gpui::{
    div, prelude::*, px, rgba, svg, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, Window,
};

use crate::config::{self, hsv_to_rgba, rgba_to_hsv, ColorKey};
use crate::ui::popup::horizontal_divider;

use super::{
    HsvChannel, ThemeWindow, GROUPS, THEME_GAP, THEME_GROUP_GAP, THEME_GROUP_TITLE_HEIGHT,
    THEME_HEADER_HEIGHT, THEME_PADDING, THEME_ROW_GAP, THEME_ROW_HEIGHT, THEME_SLIDER_GAP,
};

impl Render for ThemeWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current_rgba = config::get_color(self.selected);
        let (h, s, v) = self.hsv;

        let steps = 96usize;
        let hue_stops: Vec<u32> = (0..steps)
            .map(|i| hsv_to_rgba(i as f32 / (steps - 1) as f32 * 360.0, 1.0, 1.0))
            .collect();
        let sat_stops: Vec<u32> = (0..steps)
            .map(|i| hsv_to_rgba(h, i as f32 / (steps - 1) as f32, v.max(0.2)))
            .collect();
        let val_stops: Vec<u32> = (0..steps)
            .map(|i| hsv_to_rgba(h, s, i as f32 / (steps - 1) as f32))
            .collect();

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(THEME_HEADER_HEIGHT))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        svg()
                            .path("icons/settings.svg")
                            .size(px(16.0))
                            .text_color(config::accent_color()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(config::text_color())
                            .child("Theme Colors"),
                    ),
            )
            .child(
                div()
                    .id("theme-save-btn")
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded_md()
                    .bg(config::accent_color_alpha(0x33))
                    .hover(|st| st.bg(config::accent_color_alpha(0x55)))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(config::text_color())
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, _| {
                            this.popup.ignore_swipe();
                            let _ = config::save_colors_to_config();
                        }),
                    )
                    .child("Save"),
            );

        let group_columns = GROUPS.iter().map(|(title, keys)| {
            let cells = keys.iter().copied().map(|key| {
                let active = key == self.selected;
                let c = config::get_color(key);
                div()
                    .id(("theme-key", key as usize))
                    .w_full()
                    .h(px(THEME_ROW_HEIGHT))
                    .px(px(8.0))
                    .rounded_md()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .bg(if active {
                        config::text_color_alpha(0x1f)
                    } else {
                        config::text_color_alpha(0x0a)
                    })
                    .border_1()
                    .border_color(if active {
                        config::accent_color_alpha(0xaa)
                    } else {
                        config::text_color_alpha(0x14)
                    })
                    .hover(|st| st.bg(config::text_color_alpha(0x22)))
                    .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                        let next = if *is_hovered {
                            Some(key)
                        } else if this.hovered == Some(key) {
                            None
                        } else {
                            this.hovered
                        };
                        if next != this.hovered {
                            this.hovered = next;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            this.select_key(key, cx);
                        }),
                    )
                    .child(
                        div()
                            .size(px(12.0))
                            .rounded_full()
                            .bg(rgba(c))
                            .border_1()
                            .border_color(config::text_color_alpha(0x44)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(config::text_color())
                            .child(key.label()),
                    )
            });

            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(THEME_ROW_GAP))
                .child(
                    div()
                        .h(px(THEME_GROUP_TITLE_HEIGHT))
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(config::text_color_alpha(0x77))
                        .child(*title),
                )
                .children(cells)
        })
        .collect::<Vec<_>>();

        let info_key = self.hovered.unwrap_or(self.selected);
        let selected_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .size(px(12.0))
                            .rounded_sm()
                            .bg(rgba(config::get_color(info_key)))
                            .border_1()
                            .border_color(config::text_color_alpha(0x44)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(config::text_color())
                            .child(info_key.label()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(config::text_color_alpha(0x88))
                            .child(format!("— {}", info_key.description())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .when(
                        !matches!(self.selected, ColorKey::Background | ColorKey::Accent)
                            && current_rgba != config::get_color(ColorKey::Accent),
                        |el| {
                            let key = self.selected;
                            el.child(
                                div()
                                    .id("theme-couple-accent-btn")
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded_sm()
                                    .bg(config::accent_color_alpha(0x33))
                                    .hover(|st| st.bg(config::accent_color_alpha(0x55)))
                                    .text_xs()
                                    .text_color(config::text_color())
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                            this.popup.ignore_swipe();
                                            config::couple_to_accent(key);
                                            this.hsv = rgba_to_hsv(config::get_color(key));
                                            let _ = config::save_colors_to_config();
                                            cx.refresh_windows();
                                        }),
                                    )
                                    .child("Link"),
                            )
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(config::text_color_alpha(0xaa))
                            .child(config::format_hex_rgb(current_rgba)),
                    ),
            );

        let panel = self
            .popup
            .panel_body("theme-panel-body", cx)
            .p(px(THEME_PADDING))
            .gap(px(THEME_GAP))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(ch) = this.dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        let right_pad = if ch == HsvChannel::RotateSpeed { 44.0 } else { 0.0 };
                        let r = this.slider_ratio(f32::from(ev.position.x), right_pad);
                        this.apply_channel(ch, r, cx);
                    } else {
                        this.dragging = None;
                        let _ = config::save_colors_to_config();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    if this.dragging.take().is_some() {
                        let _ = config::save_colors_to_config();
                    }
                }),
            )
            .child(header)
            .child(horizontal_divider())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(THEME_GROUP_GAP))
                    .children(group_columns),
            )
            .child(horizontal_divider())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(THEME_SLIDER_GAP))
                    .child(selected_bar)
                    .child(self.render_hsv_slider(HsvChannel::Hue, "H", h / 360.0, hue_stops, cx))
                    .child(self.render_hsv_slider(HsvChannel::Sat, "S", s, sat_stops, cx))
                    .child(self.render_hsv_slider(HsvChannel::Val, "V", v, val_stops, cx)),
            )
            .child(self.render_swatch_row(cx))
            .child(self.render_tray_outline_row(cx))
            .child(self.render_speed_row(cx));

        self.popup.wrap_panel("theme-panel", self.height, panel)
    }
}
