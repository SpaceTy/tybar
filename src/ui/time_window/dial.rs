use std::f32::consts::PI;

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, Context, FontWeight, MouseButton, MouseDownEvent, PathBuilder, Pixels,
    Window,
};

use crate::config::ColorKey;

use super::state::{
    TimerState, SECS_PER_ROTATION, TIME_DIAL_SIZE, TIME_TIMER_CONTROLS_HEIGHT,
    TIME_TIMER_SECTION_HEIGHT,
};
use super::TimeWidget;

pub(super) fn angle_from_top(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let raw = (y - cy).atan2(x - cx) + PI / 2.0;
    raw.rem_euclid(2.0 * PI)
}

pub(super) fn shortest_angle_delta(prev: f32, curr: f32) -> f32 {
    let mut delta = curr - prev;
    while delta > PI {
        delta -= 2.0 * PI;
    }
    while delta <= -PI {
        delta += 2.0 * PI;
    }
    delta
}

fn draw_arc(
    center: gpui::Point<Pixels>,
    radius: f32,
    start_angle: f32,
    sweep: f32,
    stroke: f32,
    color: gpui::Rgba,
    window: &mut Window,
) {
    if sweep <= 0.001 {
        return;
    }
    let segments = ((sweep / (2.0 * PI)) * 64.0).ceil().max(4.0) as usize;
    let mut builder = PathBuilder::stroke(px(stroke));
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let angle = start_angle + sweep * t;
        let p = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if i == 0 {
            builder.move_to(p);
        } else {
            builder.line_to(p);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

impl TimeWidget {
    pub(super) fn render_timer_section(
        &self,
        timer_snapshot: &TimerState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let timer_color = if timer_snapshot.finished {
            crate::config::danger_color()
        } else if timer_snapshot.running {
            crate::config::success_color()
        } else {
            crate::config::text_color()
        };

        let remaining = timer_snapshot.remaining_secs as f32;
        let full_rotations = (remaining / SECS_PER_ROTATION).floor() as u32;
        let partial_ratio = (remaining % SECS_PER_ROTATION) / SECS_PER_ROTATION;
        let knob_angle = -PI / 2.0 + 2.0 * PI * partial_ratio;
        let dial_accent = if timer_snapshot.finished {
            crate::config::danger_color()
        } else if timer_snapshot.running {
            crate::config::success_color()
        } else {
            crate::config::accent_color()
        };
        let dial_bounds_for_paint = self.dial_bounds.clone();
        let show_full_base = full_rotations >= 1;

        let dial = div()
            .id("timer-dial")
            .relative()
            .size(px(TIME_DIAL_SIZE))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.popup.set_mouse_down(true);
                    this.popup.cancel_swipe();
                    this.start_dial_drag(event.position, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if let Ok(mut b) = dial_bounds_for_paint.lock() {
                            *b = Some(bounds);
                        }
                        let center = bounds.center();
                        let radius = (TIME_DIAL_SIZE / 2.0) - 10.0;

                        draw_arc(center, radius, -PI / 2.0, 2.0 * PI, 7.0, crate::config::text_color_alpha(0x1a), window);

                        let mut major_ticks = PathBuilder::stroke(px(1.5));
                        let mut minor_ticks = PathBuilder::stroke(px(1.0));
                        for i in 0..15 {
                            let angle = -PI / 2.0 + (i as f32 / 15.0) * 2.0 * PI;
                            let is_major = i % 5 == 0;
                            let inner = radius - if is_major { 11.0 } else { 8.0 };
                            let outer = radius - 5.5;
                            let p0 = point(center.x + px(inner * angle.cos()), center.y + px(inner * angle.sin()));
                            let p1 = point(center.x + px(outer * angle.cos()), center.y + px(outer * angle.sin()));
                            let b = if is_major { &mut major_ticks } else { &mut minor_ticks };
                            b.move_to(p0);
                            b.line_to(p1);
                        }
                        if let Ok(path) = minor_ticks.build() {
                            window.paint_path(path, crate::config::text_color_alpha(0x28));
                        }
                        if let Ok(path) = major_ticks.build() {
                            window.paint_path(path, crate::config::text_color_alpha(0x66));
                        }

                        if show_full_base {
                            let mut base_color = dial_accent;
                            base_color.a = 0.35;
                            draw_arc(center, radius, -PI / 2.0, 2.0 * PI, 7.0, base_color, window);
                        }

                        draw_arc(
                            center,
                            radius,
                            -PI / 2.0,
                            2.0 * PI * partial_ratio,
                            7.0,
                            dial_accent,
                            window,
                        );

                        let knob_x = center.x + px(radius * knob_angle.cos());
                        let knob_y = center.y + px(radius * knob_angle.sin());
                        let knob_r = 5.5;
                        let mut knob = PathBuilder::fill();
                        for i in 0..=20 {
                            let a = (i as f32 / 20.0) * 2.0 * PI;
                            let p = point(
                                knob_x + px(knob_r * a.cos()),
                                knob_y + px(knob_r * a.sin()),
                            );
                            if i == 0 {
                                knob.move_to(p);
                            } else {
                                knob.line_to(p);
                            }
                        }
                        if let Ok(path) = knob.build() {
                            window.paint_path(path, crate::config::text_color());
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(timer_color)
                            .child(timer_snapshot.formatted()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0x77))
                            .child(if full_rotations > 0 {
                                format!("+{full_rotations}×15m")
                            } else {
                                "15m / turn".to_string()
                            }),
                    ),
            );

        let action_label = if timer_snapshot.running {
            "Pause"
        } else if timer_snapshot.finished {
            "Restart"
        } else {
            "Start"
        };

        div()
            .w_full()
            .h(px(TIME_TIMER_SECTION_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(dial)
            .child(
                div()
                    .w_full()
                    .h(px(TIME_TIMER_CONTROLS_HEIGHT))
                    .flex()
                    .flex_row()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("timer-toggle")
                            .flex_1()
                            .h_full()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(if timer_snapshot.running {
                                crate::config::color_alpha(ColorKey::Power, 0x2e)
                            } else {
                                crate::config::color_alpha(ColorKey::Success, 0x2e)
                            })
                            .text_color(if timer_snapshot.running {
                                crate::config::power_color()
                            } else {
                                crate::config::success_color()
                            })
                            .hover(|s| s.bg(crate::config::text_color_alpha(0x26)))
                            .child(action_label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Ok(mut t) = this.timer.lock() {
                                    t.toggle_running();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("timer-reset")
                            .px(px(12.))
                            .h_full()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .bg(crate::config::text_color_alpha(0x12))
                            .text_color(crate::config::text_color_alpha(0xbb))
                            .hover(|s| s.bg(crate::config::text_color_alpha(0x24)))
                            .child("Reset")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Ok(mut t) = this.timer.lock() {
                                    t.reset();
                                }
                                cx.notify();
                            })),
                    ),
            )
    }
}
