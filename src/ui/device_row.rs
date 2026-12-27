use gpui::prelude::*;
use gpui::{
    div, px, svg, AnyElement, ClickEvent, FontWeight, Rgba, Window,
};

use crate::bluetooth::BluetoothDevice;

pub const DEVICE_ROW_HEIGHT: f32 = 50.0;

pub fn device_icon_path(icon_name: &str) -> &'static str {
    match icon_name {
        "audio-headphones" => "icons/audio-headphones.svg",
        "input-keyboard" => "icons/input-keyboard.svg",
        "input-mouse" => "icons/input-mouse.svg",
        "input-tablet" => "icons/input-tablet.svg",
        "phone" => "icons/phone.svg",
        "computer" => "icons/computer.svg",
        "camera-photo" => "icons/camera-photo.svg",
        "camera-video" => "icons/camera-video.svg",
        _ => "icons/bluetooth.svg",
    }
}

pub fn render_switch(checked: bool) -> impl IntoElement {
    let track_color: Rgba = if checked {
        crate::config::switch_color()
    } else {
        crate::config::text_color_alpha(0x33)
    };
    let knob_margin = if checked { px(20.) } else { px(2.) };

    div()
        .flex()
        .flex_row()
        .items_center()
        .w(px(38.))
        .h(px(20.))
        .rounded_full()
        .bg(track_color)
        .child(
            div()
                .size(px(16.))
                .rounded_full()
                .bg(crate::config::text_color())
                .ml(knob_margin),
        )
}

pub fn render_device_row(
    device: &BluetoothDevice,
    connect_handler: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    pair_handler: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let address = device.address;
    let icon_name = device.get_icon_name();

    let control: AnyElement = if device.paired {
        div()
            .id(format!("device-connect-{address}"))
            .cursor_pointer()
            .on_click(connect_handler)
            .child(render_switch(device.connected))
            .into_any_element()
    } else {
        div()
            .id(format!("device-pair-{address}"))
            .px(px(8.))
            .py(px(3.))
            .rounded_sm()
            .bg(crate::config::text_color_alpha(0x1a))
            .hover(|style| style.bg(crate::config::text_color_alpha(0x33)))
            .active(|style| style.opacity(0.8))
            .cursor_pointer()
            .text_sm()
            .on_click(pair_handler)
            .child("Pair")
            .into_any_element()
    };

    div()
        .id(format!("device-row-{address}"))
        .flex()
        .flex_row()
        .items_center()
        .h(px(DEVICE_ROW_HEIGHT))
        .gap(px(8.))
        .px(px(8.))
        .rounded_sm()
        .hover(|style| style.bg(crate::config::text_color_alpha(0x1a)))
        .child(
            svg()
                .path(device_icon_path(&icon_name))
                .size(px(16.))
                .flex_none()
                .text_color(crate::config::text_color()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_sm()
                        .truncate()
                        .child(device.name.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(crate::config::text_color_alpha(0xb3))
                        .truncate()
                        .child(address.to_string()),
                ),
        )
        .child(control)
}
