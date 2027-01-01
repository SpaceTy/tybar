use gpui::prelude::*;
use gpui::{div, px, Context, ElementId, FontWeight, MouseButton, Stateful};

use crate::recorder::save_config;

use super::{RecordingWidget, RECORDING_CHIP_HEIGHT, RECORDING_LABEL_HEIGHT};

const FPS_OPTIONS: [u32; 3] = [30, 60, 120];
const QUALITY_OPTIONS: [(&str, &str); 4] = [
    ("medium", "Med"),
    ("high", "High"),
    ("very_high", "V.High"),
    ("ultra", "Ultra"),
];

impl RecordingWidget {
    fn chip(&self, id: impl Into<ElementId>, label: String, active: bool) -> Stateful<gpui::Div> {
        let bg = if active {
            crate::config::accent_color_alpha(0x22)
        } else {
            crate::config::text_color_alpha(0x0d)
        };
        let border = if active {
            crate::config::accent_color_alpha(0x99)
        } else {
            crate::config::text_color_alpha(0x1c)
        };
        let fg = if active {
            crate::config::text_color()
        } else {
            crate::config::text_color_alpha(0xb8)
        };

        div()
            .id(id)
            .flex_1()
            .h(px(RECORDING_CHIP_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(11.5))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg)
            .cursor_pointer()
            .hover(|s| s.bg(crate::config::text_color_alpha(0x18)))
            .child(label)
    }

    fn section_label(&self, text: &'static str) -> impl IntoElement {
        div()
            .h(px(RECORDING_LABEL_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(crate::config::text_color_alpha(0x8c))
            .child(text)
    }

    pub(super) fn render_option_sections(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut source_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(RECORDING_CHIP_HEIGHT))
            .flex_none();
        for (idx, mon) in self.monitors.iter().take(2).enumerate() {
            let id = mon.id.clone();
            let active = self.config.target == id;
            source_row = source_row.child(self.chip(("rec-src", idx), id.clone(), active).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.config.target = id.clone();
                    this.config.target_label = id.clone();
                    save_config(&this.config);
                    cx.notify();
                }),
            ));
        }
        source_row = source_row.child(
            self.chip("rec-src-region", "Region".to_string(), self.config.target == "region")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.config.target = "region".to_string();
                        this.config.target_label = "Region".to_string();
                        save_config(&this.config);
                        cx.notify();
                    }),
                ),
        );

        let mut fps_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(RECORDING_CHIP_HEIGHT))
            .flex_none();
        for fps in FPS_OPTIONS {
            fps_row = fps_row.child(
                self.chip(("rec-fps", fps as usize), format!("{fps} fps"), self.config.fps == fps)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.config.fps = fps;
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
            );
        }

        let mut quality_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(RECORDING_CHIP_HEIGHT))
            .flex_none();
        for (idx, (val, label)) in QUALITY_OPTIONS.iter().enumerate() {
            let val_str = (*val).to_string();
            quality_row = quality_row.child(
                self.chip(("rec-qual", idx), (*label).to_string(), self.config.quality == *val)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.config.quality = val_str.clone();
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
            );
        }

        let toggles_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(RECORDING_CHIP_HEIGHT))
            .flex_none()
            .child(
                self.chip("rec-sys-audio", "System".to_string(), self.config.record_system_audio)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.config.record_system_audio = !this.config.record_system_audio;
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
            )
            .child(
                self.chip("rec-mic", "Mic".to_string(), self.config.record_mic).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.config.record_mic = !this.config.record_mic;
                        save_config(&this.config);
                        cx.notify();
                    }),
                ),
            )
            .child(
                self.chip("rec-cursor", "Cursor".to_string(), self.config.include_cursor)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.config.include_cursor = !this.config.include_cursor;
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
            );

        let section = |title: &'static str, row: gpui::Div| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .flex_none()
                .child(self.section_label(title))
                .child(row)
                .into_any_element()
        };
        vec![
            section("SOURCE", source_row),
            section("FRAME RATE", fps_row),
            section("QUALITY", quality_row),
            section("AUDIO & CURSOR", toggles_row),
        ]
    }
}
