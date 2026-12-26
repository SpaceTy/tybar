use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, rgb, rgba, svg, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Render, Subscription, Window,
};

use crate::battery::{now_unix_secs, BatterySample};
use crate::ui::{
    finish_swipe_close, update_swipe_close_drag, wrap_widget_animation_with_corners,
    WIDGET_CLOSE_DURATION,
};

pub const BATTERY_WIDGET_WIDTH: f32 = 340.0;
const PADDING: f32 = 12.0;
const HEADER_HEIGHT: f32 = 28.0;
const GAP: f32 = 10.0;
const GRAPH_HEIGHT: f32 = 112.0;
const AXIS_HEIGHT: f32 = 16.0;

pub const BATTERY_WIDGET_HEIGHT: f32 =
    PADDING * 2.0 + HEADER_HEIGHT + GAP + GRAPH_HEIGHT + 4.0 + AXIS_HEIGHT;

const WINDOW_24H_SECS: f64 = 24.0 * 60.0 * 60.0;

pub struct BatteryWidget {
    samples: Vec<BatterySample>,
    battery_pct: u32,
    battery_charging: bool,
    battery_plugged: bool,
    mouse_down: bool,
    swipe_start_y: Option<f32>,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

fn battery_color(pct: u32, charging: bool, plugged: bool) -> gpui::Rgba {
    if charging || plugged {
        rgb(0xa6e3a1)
    } else if pct <= 20 {
        rgb(0xf38ba8)
    } else if pct <= 40 {
        rgb(0xfab387)
    } else if pct <= 60 {
        rgb(0xf9e2af)
    } else {
        rgb(0xa6e3a1)
    }
}

impl BatteryWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        samples: Vec<BatterySample>,
        battery_pct: u32,
        battery_charging: bool,
        battery_plugged: bool,
        flush_right: bool,
    ) -> Self {
        let mut this = Self {
            samples,
            battery_pct,
            battery_charging,
            battery_plugged,
            mouse_down: false,
            swipe_start_y: None,
            was_active: window.is_window_active(),
            close_started: None,
            flush_right,
            _subscriptions: Vec::new(),
        };

        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
                return;
            }
            if !this.was_active {
                return;
            }
            if !this.mouse_down {
                this.start_close(window, cx);
                return;
            }

            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..10 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let should_stop = match this.update_in(cx, |this, window, cx| {
                        if window.is_window_active() {
                            return true;
                        }
                        if !this.mouse_down {
                            this.start_close(window, cx);
                            return true;
                        }
                        false
                    }) {
                        Ok(stop) => stop,
                        Err(_) => true,
                    };
                    if should_stop {
                        break;
                    }
                }
            })
            .detach();
        });
        this._subscriptions.push(activation_subscription);

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_started.is_some() {
            return;
        }
        self.close_started = Some(Instant::now());
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(WIDGET_CLOSE_DURATION)
                .await;
            let _ = this.update_in(cx, |_this, window, _cx| {
                window.remove_window();
            });
        })
        .detach();
    }

    fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.mouse_down = false;
        let Some(start_y) = self.swipe_start_y.take() else {
            return;
        };
        if finish_swipe_close(start_y, y) {
            self.start_close(window, cx);
        } else {
            cx.notify();
        }
    }

    fn render_graph(&self, accent: gpui::Rgba) -> impl IntoElement {
        let samples = self.samples.clone();
        let now = now_unix_secs() as f64;
        let start = now - WINDOW_24H_SECS;

        div()
            .relative()
            .w_full()
            .h(px(GRAPH_HEIGHT))
            .rounded(px(8.))
            .bg(rgba(0xffffff0f))
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let w = bounds.size.width.as_f32().max(1.0);
                        let h = bounds.size.height.as_f32().max(1.0);
                        let pad_x = 8.0;
                        let pad_y = 8.0;
                        let plot_w = (w - pad_x * 2.0).max(1.0);
                        let plot_h = (h - pad_y * 2.0).max(1.0);

                        // Horizontal grid lines at 0%, 50%, 100%
                        for level in [0.0_f32, 0.5, 1.0] {
                            let y = bounds.origin.y + px(pad_y + (1.0 - level) * plot_h);
                            let mut grid = PathBuilder::stroke(px(1.0));
                            grid.move_to(point(bounds.origin.x + px(pad_x), y));
                            grid.line_to(point(bounds.origin.x + px(pad_x + plot_w), y));
                            if let Ok(path) = grid.build() {
                                window.paint_path(path, rgba(0xffffff1a));
                            }
                        }

                        if samples.len() >= 2 {
                            let mut builder = PathBuilder::stroke(px(2.0));
                            for (i, s) in samples.iter().enumerate() {
                                let tx = ((s.timestamp as f64 - start) / WINDOW_24H_SECS)
                                    .clamp(0.0, 1.0) as f32;
                                let ty = (s.pct.min(100) as f32) / 100.0;
                                let x = bounds.origin.x + px(pad_x + tx * plot_w);
                                let y = bounds.origin.y + px(pad_y + (1.0 - ty) * plot_h);
                                let p = point(x, y);
                                if i == 0 {
                                    builder.move_to(p);
                                } else {
                                    builder.line_to(p);
                                }
                            }
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, accent);
                            }
                        }
                    },
                )
                .size_full(),
            )
            .when(self.samples.len() < 2, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(rgba(0xffffff80))
                        .child("Collecting battery history…"),
                )
            })
    }
}

impl Render for BatteryWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let icon = if self.battery_charging || self.battery_plugged {
            "icons/battery-charging.svg"
        } else {
            "icons/battery.svg"
        };
        let accent = battery_color(self.battery_pct, self.battery_charging, self.battery_plugged);
        let status_label = if self.battery_charging {
            "Charging"
        } else if self.battery_plugged {
            "Plugged in"
        } else {
            "Last 24h"
        };

        let body = div()
            .id("battery-widget-root")
            .w_full()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .p(px(PADDING))
            .gap(px(GAP))
            .when(self.flush_right, |el| el.rounded_bl(px(12.)))
            .when(!self.flush_right, |el| el.rounded_b(px(12.)))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.mouse_down = true;
                    this.swipe_start_y = Some(event.position.y.as_f32());
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                if !this.mouse_down || event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if let Some(start_y) = this.swipe_start_y {
                    if update_swipe_close_drag(
                        start_y,
                        event.position.y.as_f32(),
                        BATTERY_WIDGET_HEIGHT,
                    ) {
                        cx.notify();
                    }
                }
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
            .child(
                div()
                    .h(px(HEADER_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(svg().path(icon).size(px(16.)).text_color(accent))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child("Battery"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgba(0xffffff99))
                            .child(status_label),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(accent)
                            .child(format!("{}%", self.battery_pct)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(self.render_graph(accent))
                    .child(
                        div()
                            .h(px(AXIS_HEIGHT))
                            .flex()
                            .flex_row()
                            .items_center()
                            .text_xs()
                            .text_color(rgba(0xffffff80))
                            .child("-24h")
                            .child(div().flex_1())
                            .child("-12h")
                            .child(div().flex_1())
                            .child("Now"),
                    ),
            );

        wrap_widget_animation_with_corners(
            "battery-widget",
            self.close_started.is_some(),
            BATTERY_WIDGET_HEIGHT,
            self.flush_right,
            body,
        )
    }
}
