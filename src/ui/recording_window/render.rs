use gpui::prelude::*;
use gpui::{div, px, svg, Context, FontWeight, MouseButton, Render, Window};

use crate::recorder::{format_duration, open_recordings_dir};
use crate::ui::popup::horizontal_divider;

use super::{
    recording_widget_height, RecordingWidget, RECORDING_BUTTON_HEIGHT, RECORDING_FOOTER_HEIGHT,
    RECORDING_GAP, RECORDING_HEADER_HEIGHT, RECORDING_PADDING, RECORDING_STATUS_HEIGHT,
    RECORDING_WIDGET_WIDTH,
};

impl Render for RecordingWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.popup.is_closing() {
            let target_h = recording_widget_height(
                self.is_recording,
                self.error_message.is_some(),
                self.last_path.is_some(),
                self.max_height,
            );
            self.widget_height = target_h;
            let full_w = RECORDING_WIDGET_WIDTH + self.popup.corners.extra_width();
            self.resize.tick(full_w, target_h, window, cx);
        }
        let widget_height = self.widget_height;

        let header = div()
            .h(px(RECORDING_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        svg()
                            .path("icons/camera-video.svg")
                            .size(px(16.0))
                            .text_color(if self.is_recording {
                                crate::config::danger_color()
                            } else {
                                crate::config::accent_color()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color())
                            .child("Screen Recorder"),
                    ),
            )
            .child(
                div()
                    .id("recording-open-folder")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .text_size(px(11.0))
                    .text_color(crate::config::text_color_alpha(0xb3))
                    .cursor_pointer()
                    .hover(|s| s.bg(crate::config::text_color_alpha(0x18)))
                    .on_mouse_down(MouseButton::Left, |_, _, _| open_recordings_dir())
                    .child("Folder"),
            );

        let mut content = self
            .popup
            .panel_body("recording-panel", cx)
            .h(px(widget_height))
            .p(px(RECORDING_PADDING))
            .gap(px(RECORDING_GAP))
            .child(header)
            .child(horizontal_divider());

        if self.is_recording {
            content = content.child(
                div()
                    .h(px(RECORDING_STATUS_HEIGHT))
                    .flex_none()
                    .w_full()
                    .px(px(12.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(crate::config::danger_color())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .bg(crate::config::danger_color()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(crate::config::text_color())
                                    .child(format!("Recording {}", self.active_target_label)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::danger_color())
                            .child(format_duration(self.elapsed)),
                    ),
            );
        } else {
            content = content.children(self.render_option_sections(cx));
        }

        if let Some(err) = &self.error_message {
            content = content.child(
                div()
                    .h(px(RECORDING_FOOTER_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .text_color(crate::config::danger_color())
                    .overflow_hidden()
                    .child(err.clone()),
            );
        }

        let button_bg = if self.is_recording {
            crate::config::danger_color()
        } else {
            crate::config::accent_color()
        };
        let button_label = if self.busy {
            if self.is_recording { "Stopping..." } else { "Starting..." }
        } else if self.is_recording {
            "Stop Recording"
        } else {
            "Start Recording"
        };

        content = content.child(
            div()
                .id("recording-toggle-btn")
                .h(px(RECORDING_BUTTON_HEIGHT))
                .flex_none()
                .w_full()
                .rounded(px(10.0))
                .bg(button_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(crate::config::background_color())
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.toggle_recording(window, cx)),
                )
                .child(button_label),
        );

        if !self.is_recording {
            if let Some(path) = &self.last_path {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("saved");
                content = content.child(
                    div()
                        .h(px(RECORDING_FOOTER_HEIGHT))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .text_color(crate::config::text_color_alpha(0x8c))
                        .child(format!("Saved: {name}")),
                );
            }
        }

        self.popup
            .wrap_panel("recording-widget", widget_height, content)
    }
}
