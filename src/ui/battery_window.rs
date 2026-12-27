use std::sync::Arc;

use gpui::prelude::*;
use gpui::{canvas, div, point, px, rgb, svg, Context, FontWeight, PathBuilder, Render, Subscription, Window};

use crate::battery::{now_unix_secs, BatterySample};
use crate::ui::popup::{PopupCorners, PopupLifecycle};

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
    samples: Arc<Vec<BatterySample>>,
    battery_pct: u32,
    battery_charging: bool,
    battery_plugged: bool,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

fn battery_color(pct: u32, charging: bool, plugged: bool) -> gpui::Rgba {
    if charging || plugged {
        crate::config::success_color()
    } else if pct <= 20 {
        crate::config::danger_color()
    } else if pct <= 40 {
        rgb(0xfab387)
    } else if pct <= 60 {
        crate::config::power_color()
    } else {
        crate::config::success_color()
    }
}

impl BatteryWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        samples: Arc<Vec<BatterySample>>,
        battery_pct: u32,
        battery_charging: bool,
        battery_plugged: bool,
        corners: PopupCorners,
    ) -> Self {
        let mut this = Self {
            samples,
            battery_pct,
            battery_charging,
            battery_plugged,
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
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
            .bg(crate::config::text_color_alpha(0x0f))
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

                        // Horizontal grid lines at 0%, 50%, 100% (batched into one path)
                        let mut grid = PathBuilder::stroke(px(1.0));
                        for level in [0.0_f32, 0.5, 1.0] {
                            let y = bounds.origin.y + px(pad_y + (1.0 - level) * plot_h);
                            grid.move_to(point(bounds.origin.x + px(pad_x), y));
                            grid.line_to(point(bounds.origin.x + px(pad_x + plot_w), y));
                        }
                        if let Ok(path) = grid.build() {
                            window.paint_path(path, crate::config::text_color_alpha(0x1a));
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
                        .text_color(crate::config::text_color_alpha(0x80))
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

        let body = PopupLifecycle::attach_swipe_handlers(
            self.popup
                .corners
                .apply_bottom_rounding(
                    div()
                        .id("battery-widget-root")
                        .w_full()
                        .h_full()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .p(px(PADDING))
                        .gap(px(GAP)),
                )
                .bg(crate::config::theme_color())
                .text_color(crate::config::text_color()),
            cx,
            |w| &mut w.popup,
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
                            .text_color(crate::config::text_color())
                            .child("Battery"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0x99))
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
                            .text_color(crate::config::text_color_alpha(0x80))
                            .child("-24h")
                            .child(div().flex_1())
                            .child("-12h")
                            .child(div().flex_1())
                            .child("Now"),
                    ),
            );

        self.popup
            .wrap_panel("battery-widget", BATTERY_WIDGET_HEIGHT, body)
    }
}
