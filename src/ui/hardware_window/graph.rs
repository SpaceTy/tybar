use gpui::prelude::*;
use gpui::{canvas, div, point, px, FontWeight, PathBuilder};

use super::metrics::{core_color, HISTORY_LEN};
use super::{HardwareWidget, CPU_GRAPH_EXTRA_WIDTH};

impl HardwareWidget {
    pub(super) fn render_cpu_graph(&self) -> impl IntoElement {
        let history = self.core_history.clone();
        let cores = history.len();

        div()
            .w(px(CPU_GRAPH_EXTRA_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .py(px(10.))
            .pl(px(10.))
            .pr(px(6.))
            .border_r_1()
            .border_color(crate::config::text_color_alpha(0x1a))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color_alpha(0xcc))
                            .child(format!("Per-core ({cores})")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0x80))
                            .child("30s"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .rounded(px(6.))
                    .bg(crate::config::text_color_alpha(0x0f))
                    .overflow_hidden()
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                let w = bounds.size.width.as_f32().max(1.0);
                                let h = bounds.size.height.as_f32().max(1.0);
                                let pad = 6.0;
                                let plot_h = (h - pad * 2.0).max(1.0);
                                let step_x = w / (HISTORY_LEN.saturating_sub(1).max(1) as f32);

                                for (core_idx, series) in history.iter().enumerate() {
                                    if series.len() < 2 {
                                        continue;
                                    }
                                    let mut builder = PathBuilder::stroke(px(1.25));
                                    let offset = HISTORY_LEN.saturating_sub(series.len());
                                    for (i, &val) in series.iter().enumerate() {
                                        let x = bounds.origin.x + px((offset + i) as f32 * step_x);
                                        let y = bounds.origin.y
                                            + px(pad + (1.0 - val.clamp(0.0, 1.0)) * plot_h);
                                        let p = point(x, y);
                                        if i == 0 {
                                            builder.move_to(p);
                                        } else {
                                            builder.line_to(p);
                                        }
                                    }
                                    if let Ok(path) = builder.build() {
                                        window.paint_path(path, core_color(core_idx));
                                    }
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
    }
}
