use std::f32::consts::PI;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{canvas, div, px, rgba, Context, FontWeight, Render, Window};

use crate::ui::anim_debug_enabled;

use super::metrics::{draw_radial_history, draw_ring_arc, parse_power_ratio};
use super::{
    HardwareWidget, MetricKind, CPU_GRAPH_EXTRA_WIDTH, HARDWARE_WIDGET_HEIGHT,
    HARDWARE_WIDGET_WIDTH,
};

impl HardwareWidget {
    fn render_ring_card(
        &self,
        id: &'static str,
        kind: MetricKind,
        label: String,
        value_text: String,
        pct: u32,
        accent: gpui::Rgba,
        radial_history: Arc<Vec<f32>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_hovered =
            self.hovered_metric == Some(kind) || (kind == MetricKind::Cpu && self.cpu_expanded);
        let ratio = (pct.min(100) as f32) / 100.0;

        let mut card = div()
            .id(id)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(1.))
            .flex_1()
            .py(px(3.))
            .px(px(1.))
            .rounded(px(8.))
            .bg(if is_hovered {
                crate::config::text_color_alpha(0x14)
            } else {
                rgba(0x00000000)
            })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered_metric = Some(kind);
                } else if this.hovered_metric == Some(kind) {
                    this.hovered_metric = None;
                }
                cx.notify();
            }))
            .child(
                div()
                    .relative()
                    .size(px(54.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                let center = bounds.center();
                                let radius = (bounds
                                    .size
                                    .width
                                    .as_f32()
                                    .min(bounds.size.height.as_f32())
                                    / 2.0)
                                    - 3.5;
                                draw_ring_arc(
                                    center,
                                    radius,
                                    -PI / 2.0,
                                    2.0 * PI,
                                    4.5,
                                    crate::config::text_color_alpha(0x1f),
                                    window,
                                );
                                draw_radial_history(center, radius, &radial_history, accent, window);
                                draw_ring_arc(
                                    center,
                                    radius,
                                    -PI / 2.0,
                                    2.0 * PI * ratio,
                                    4.5,
                                    accent,
                                    window,
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(crate::config::text_color())
                            .child(value_text),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent)
                    .child(label),
            );

        if kind == MetricKind::Cpu {
            card = card
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| this.toggle_cpu_graph(window, cx)));
        }
        card
    }
}

impl Render for HardwareWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((raw_t, expanding, done)) = self.cpu_anim.tick(window, cx) {
            if anim_debug_enabled() {
                println!(
                    "[HW-ANIM] expanding={} raw_t={:.3} progress={:.3} width={:.1} done={}",
                    expanding,
                    raw_t,
                    self.cpu_anim.value(),
                    self.current_width(),
                    done
                );
            }
        }

        let power_text = if self.stats.power_watts.is_empty() {
            "—".to_string()
        } else {
            self.stats.power_watts.clone()
        };
        let power_pct = (parse_power_ratio(&power_text) * 100.0) as u32;

        let gauges = div()
            .w(px(HARDWARE_WIDGET_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.))
            .py(px(8.))
            .px(px(4.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(2.))
                    .child(self.render_ring_card(
                        "hw-cpu",
                        MetricKind::Cpu,
                        if self.extra.core_count > 0 {
                            format!("{}c CPU", self.extra.core_count)
                        } else {
                            "CPU".to_string()
                        },
                        format!("{}%", self.stats.cpu_pct),
                        self.stats.cpu_pct,
                        crate::config::accent_color(),
                        self.history.cpu.clone(),
                        cx,
                    ))
                    .child(self.render_ring_card(
                        "hw-mem",
                        MetricKind::Memory,
                        if self.extra.mem_total_gb > 0.0 {
                            format!(
                                "{:.1}/{:.1}G Mem",
                                self.extra.mem_used_gb, self.extra.mem_total_gb
                            )
                        } else {
                            "Mem".to_string()
                        },
                        format!("{}%", self.stats.mem_pct),
                        self.stats.mem_pct,
                        crate::config::secondary_accent_color(),
                        self.history.mem.clone(),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(2.))
                    .child(self.render_ring_card(
                        "hw-disk",
                        MetricKind::Disk,
                        "Disk".to_string(),
                        format!("{}%", self.stats.disk_pct),
                        self.stats.disk_pct,
                        crate::config::disk_color(),
                        Arc::new(Vec::new()),
                        cx,
                    ))
                    .child(self.render_ring_card(
                        "hw-power",
                        MetricKind::Power,
                        "Power".to_string(),
                        power_text,
                        power_pct,
                        crate::config::power_color(),
                        self.history.power.clone(),
                        cx,
                    )),
            );

        let cpu_progress = self.cpu_anim.value();
        let body = self
            .popup
            .panel_body("hardware-widget-root", cx)
            .flex_row()
            .justify_end()
            .items_stretch()
            .h(px(HARDWARE_WIDGET_HEIGHT))
            .when(cpu_progress > 0.001, |el| {
                el.child(
                    div()
                        .w(px((CPU_GRAPH_EXTRA_WIDTH * cpu_progress).round()))
                        .h_full()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .overflow_hidden()
                        .child(self.render_cpu_graph()),
                )
            })
            .child(gauges);

        let fillet_extra = self.popup.corners.extra_width();
        let inner = self
            .popup
            .wrap_panel("hardware-widget", HARDWARE_WIDGET_HEIGHT, body);

        div()
            .size_full()
            .flex()
            .flex_row()
            .justify_end()
            .child(
                div()
                    .w(px(self.current_width() + fillet_extra))
                    .h_full()
                    .child(inner),
            )
    }
}
