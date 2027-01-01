use gpui::prelude::*;
use gpui::{
    div, px, svg, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Render, Window,
};

use crate::audio::AudioDevice;
use crate::ui::popup::{horizontal_divider, slider_track_and_thumb};

use super::{
    sound_widget_height, SliderKind, SoundWidget, ICON_BUTTON_SIZE, ROW_GAP, ROW_PADDING_X,
    SOUND_DEVICE_ROW_HEIGHT, SOUND_GAP, SOUND_PADDING, SOUND_ROW_HEIGHT,
    SOUND_SECTION_HEADER_HEIGHT,
};

const THUMB_SIZE: f32 = 18.0;

impl SoundWidget {
    fn render_slider_row(
        &self,
        id: &'static str,
        kind: SliderKind,
        icon_path: &'static str,
        title: &'static str,
        value: f64,
        muted: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pct = value.clamp(0.0, 100.0);
        let fill_color = if muted {
            crate::config::text_color_alpha(0x4d)
        } else {
            crate::config::slider_color()
        };
        let (track_left, track_right) = Self::slider_x_bounds();
        let (track, thumb) =
            slider_track_and_thumb(pct, fill_color, (track_right - track_left).max(1.0));
        let status_label = if muted {
            "Muted".to_string()
        } else {
            format!("{}%", pct.round() as u32)
        };
        let icon_btn_id = match kind {
            SliderKind::OutputVolume => "output-icon-mute-btn",
            SliderKind::InputVolume => "input-icon-mute-btn",
        };

        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PADDING_X))
            .h(px(SOUND_ROW_HEIGHT))
            .child(
                div()
                    .id(icon_btn_id)
                    .size(px(ICON_BUTTON_SIZE))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(crate::config::text_color_alpha(0x1a)))
                    .active(|style| style.opacity(0.7))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            match kind {
                                SliderKind::OutputVolume => this.toggle_output_mute(cx),
                                SliderKind::InputVolume => this.toggle_input_mute(cx),
                            }
                        }),
                    )
                    .child(svg().path(icon_path).size(px(20.)).text_color(if muted {
                        crate::config::danger_color()
                    } else {
                        gpui::rgb(crate::config::audio_rgb())
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(crate::config::text_color())
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if muted {
                                        crate::config::danger_color()
                                    } else {
                                        crate::config::text_color_alpha(0xaa)
                                    })
                                    .child(status_label),
                            ),
                    )
                    .child(
                        div()
                            .id((id, 1usize))
                            .relative()
                            .w_full()
                            .h(px(THUMB_SIZE + 4.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.dragging_slider = Some(kind);
                                    this.popup.ignore_swipe();
                                    let val = Self::value_from_x(event.position.x.as_f32());
                                    this.set_slider_value(kind, val, cx);
                                }),
                            )
                            .child(track)
                            .child(thumb),
                    ),
            )
    }

    fn render_device_section(
        &self,
        section_id: &'static str,
        title: &'static str,
        devices: &[AudioDevice],
        is_sink: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut container = div().flex().flex_col().w_full().child(
            div()
                .h(px(SOUND_SECTION_HEADER_HEIGHT))
                .px(px(ROW_PADDING_X))
                .flex()
                .items_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(crate::config::text_color_alpha(0x80))
                .child(title),
        );

        for (idx, device) in devices.iter().enumerate() {
            let name = device.name.clone();
            let desc = device.description.clone();
            let is_default = device.is_default;
            container = container.child(
                div()
                    .id((section_id, idx))
                    .h(px(SOUND_DEVICE_ROW_HEIGHT))
                    .px(px(ROW_PADDING_X))
                    .rounded_md()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|style| style.bg(crate::config::text_color_alpha(0x14)))
                    .when(is_default, |el| el.bg(crate::config::switch_color_alpha(0x26)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.popup.ignore_swipe();
                            if is_sink {
                                this.select_sink(name.clone(), cx);
                            } else {
                                this.select_source(name.clone(), cx);
                            }
                        }),
                    )
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(if is_default {
                                crate::config::switch_color()
                            } else {
                                crate::config::text_color_alpha(0x33)
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(if is_default {
                                crate::config::text_color()
                            } else {
                                crate::config::text_color_alpha(0xcc)
                            })
                            .child(desc),
                    ),
            );
        }
        container
    }
}

impl Render for SoundWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let out_mute_icon = if self.output_muted { "icons/audio-volume-muted.svg" } else { "icons/audio-volume-high.svg" };
        let in_mute_icon = if self.input_muted { "icons/microphone-sensitivity-muted.svg" } else { "icons/audio-input-microphone.svg" };
        let sink_count = self.sinks.len();
        let source_count = self.sources.len();

        let body = self
            .popup
            .panel_body_raw("sound-root")
            .justify_center()
            .gap(px(SOUND_GAP))
            .p(px(SOUND_PADDING))
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.popup.on_pointer_down(event.position.y.as_f32());
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some(kind) = this.dragging_slider {
                    let val = Self::value_from_x(event.position.x.as_f32());
                    this.set_slider_value(kind, val, cx);
                    return;
                }
                let h = window.viewport_size().height.as_f32();
                this.popup.on_pointer_move(event, h, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .child(self.render_slider_row(
                "output-volume",
                SliderKind::OutputVolume,
                out_mute_icon,
                "Output Volume",
                self.output_volume,
                self.output_muted,
                cx,
            ))
            .child(self.render_slider_row(
                "input-volume",
                SliderKind::InputVolume,
                in_mute_icon,
                "Input Volume",
                self.input_volume,
                self.input_muted,
                cx,
            ))
            .when(sink_count > 0, |el| {
                el.child(horizontal_divider()).child(self.render_device_section(
                    "sink-device",
                    "Output Device",
                    &self.sinks,
                    true,
                    cx,
                ))
            })
            .when(source_count > 0, |el| {
                el.child(horizontal_divider()).child(self.render_device_section(
                    "source-device",
                    "Input Device",
                    &self.sources,
                    false,
                    cx,
                ))
            });

        self.popup.wrap_panel(
            "sound-widget",
            sound_widget_height(sink_count, source_count),
            body,
        )
    }
}
