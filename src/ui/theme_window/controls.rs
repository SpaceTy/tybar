use gpui::{div, prelude::*, px, rgba, Context, FontWeight, MouseButton, MouseDownEvent};

use crate::config;

use super::{
    HsvChannel, ThemeWindow, MAX_ROTATE_SPEED, PRESETS, THEME_PADDING, THEME_SLIDER_HEIGHT,
    THEME_SWATCH_ROW_HEIGHT, THEME_SWATCH_SIZE, THEME_THUMB_SIZE, THEME_TOGGLE_ROW_HEIGHT,
    THEME_WIDTH,
};

impl ThemeWindow {
    pub(super) fn render_hsv_slider(
        &self,
        channel: HsvChannel,
        label: &'static str,
        ratio: f32,
        stops: Vec<u32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let track_width = THEME_WIDTH - THEME_PADDING * 2.0 - 20.0;
        let thumb_x = (ratio * (track_width - THEME_THUMB_SIZE))
            .clamp(0.0, (track_width - THEME_THUMB_SIZE).max(0.0));
        let seg_count = stops.len();

        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(THEME_SLIDER_HEIGHT))
            .child(
                div()
                    .w(px(20.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(config::text_color_alpha(0x99))
                    .child(label),
            )
            .child(
                div()
                    .id(match channel {
                        HsvChannel::Hue => "theme-hue-slider",
                        HsvChannel::Sat => "theme-sat-slider",
                        HsvChannel::Val => "theme-val-slider",
                        HsvChannel::RotateSpeed => "theme-speed-slider",
                    })
                    .relative()
                    .flex_1()
                    .h(px(THEME_SLIDER_HEIGHT))
                    .rounded_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            this.dragging = Some(channel);
                            let r = this.slider_ratio(f32::from(ev.position.x), 0.0);
                            this.apply_channel(channel, r, cx);
                        }),
                    )
                    .children((0..seg_count).map(|i| div().flex_1().h_full().bg(rgba(stops[i]))))
                    .child(
                        div()
                            .absolute()
                            .top(px((THEME_SLIDER_HEIGHT - THEME_THUMB_SIZE) * 0.5))
                            .left(px(thumb_x))
                            .size(px(THEME_THUMB_SIZE))
                            .rounded_full()
                            .bg(config::text_color())
                            .border_2()
                            .border_color(rgba(0x00000099)),
                    ),
            )
    }

    pub(super) fn render_swatch_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(THEME_SWATCH_ROW_HEIGHT))
            .children(PRESETS.iter().copied().enumerate().map(|(i, preset)| {
                div()
                    .id(("theme-preset", i))
                    .size(px(THEME_SWATCH_SIZE))
                    .rounded_full()
                    .bg(rgba(preset))
                    .border_1()
                    .border_color(config::text_color_alpha(0x44))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            this.apply_preset(preset, cx);
                        }),
                    )
            }))
    }

    pub(super) fn render_speed_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let speed = config::rotate_accent_hue_speed();
        let ratio = (speed / MAX_ROTATE_SPEED).clamp(0.0, 1.0);
        let track_width = THEME_WIDTH - THEME_PADDING * 2.0 - 20.0 - 44.0;
        let thumb_x = (ratio * (track_width - THEME_THUMB_SIZE))
            .clamp(0.0, (track_width - THEME_THUMB_SIZE).max(0.0));
        let label_text = if speed <= 0.0 {
            "Off".to_string()
        } else {
            format!("{}°/s", speed.round() as u32)
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(THEME_TOGGLE_ROW_HEIGHT))
            .child(
                div()
                    .w(px(20.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(config::text_color_alpha(0x99))
                    .child("↻"),
            )
            .child(
                div()
                    .id("theme-rotate-speed-slider")
                    .relative()
                    .flex_1()
                    .h(px(THEME_SLIDER_HEIGHT))
                    .rounded_full()
                    .bg(config::text_color_alpha(0x1f))
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            this.dragging = Some(HsvChannel::RotateSpeed);
                            let r = this.slider_ratio(f32::from(ev.position.x), 44.0);
                            this.apply_channel(HsvChannel::RotateSpeed, r, cx);
                        }),
                    )
                    .child(
                        div()
                            .h_full()
                            .w(px(thumb_x + THEME_THUMB_SIZE * 0.5))
                            .bg(config::switch_color()),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px((THEME_SLIDER_HEIGHT - THEME_THUMB_SIZE) * 0.5))
                            .left(px(thumb_x))
                            .size(px(THEME_THUMB_SIZE))
                            .rounded_full()
                            .bg(config::text_color())
                            .border_2()
                            .border_color(rgba(0x00000099)),
                    ),
            )
            .child(
                div()
                    .w(px(44.0))
                    .pl(px(6.0))
                    .text_xs()
                    .text_color(config::text_color_alpha(0xaa))
                    .child(label_text),
            )
    }

    pub(super) fn render_tray_outline_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = config::tray_outline_enabled();
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(THEME_TOGGLE_ROW_HEIGHT))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(config::text_color_alpha(0x99))
                    .child("Tray outline"),
            )
            .child(
                div()
                    .id("theme-tray-outline-toggle")
                    .relative()
                    .w(px(34.0))
                    .h(px(18.0))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if enabled {
                        config::switch_color()
                    } else {
                        config::text_color_alpha(0x1f)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            config::set_tray_outline_enabled(!config::tray_outline_enabled());
                            let _ = config::save_colors_to_config();
                            cx.refresh_windows();
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(2.0))
                            .left(px(if enabled { 18.0 } else { 2.0 }))
                            .size(px(14.0))
                            .rounded_full()
                            .bg(config::text_color()),
                    ),
            )
    }
}
