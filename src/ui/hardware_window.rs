use std::f32::consts::PI;
use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, rgb, rgba, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseUpEvent, PathBuilder, Render, Subscription, Window,
};

use crate::ui::{
    anim_debug_enabled, close_ease, macos_swipe_ease, wrap_widget_animation_with_corners,
    WIDGET_CLOSE_DURATION,
};

pub const HARDWARE_WIDGET_WIDTH: f32 = 166.0;
pub const HARDWARE_WIDGET_HEIGHT: f32 = 168.0;
pub const CPU_GRAPH_EXTRA_WIDTH: f32 = 180.0;
const CPU_GRAPH_ANIM_DURATION: Duration = Duration::from_millis(260);
pub const HISTORY_LEN: usize = 30;

#[derive(Debug, Clone, Default)]
pub struct HardwareSnapshot {
    pub cpu_pct: u32,
    pub mem_pct: u32,
    pub disk_pct: u32,
    pub power_watts: String,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareHistory {
    pub cpu: Vec<f32>,
    pub mem: Vec<f32>,
    pub power: Vec<f32>,
}

impl HardwareHistory {
    pub fn push(&mut self, cpu_pct: u32, mem_pct: u32, power_watts: &str) {
        let cpu = (cpu_pct.min(100) as f32) / 100.0;
        let mem = (mem_pct.min(100) as f32) / 100.0;
        let power = parse_power_ratio(power_watts);
        push_capped(&mut self.cpu, cpu, HISTORY_LEN);
        push_capped(&mut self.mem, mem, HISTORY_LEN);
        push_capped(&mut self.power, power, HISTORY_LEN);
    }
}

fn push_capped(buf: &mut Vec<f32>, val: f32, max_len: usize) {
    buf.push(val);
    if buf.len() > max_len {
        buf.remove(0);
    }
}

fn parse_power_ratio(power_watts: &str) -> f32 {
    power_watts
        .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
        .parse::<f32>()
        .map(|w| (w / 45.0).clamp(0.0, 1.0))
        .unwrap_or(0.0)
}

#[derive(Debug, Clone, Default)]
struct ExtraHardwareInfo {
    mem_used_gb: f32,
    mem_total_gb: f32,
    disk_used_gb: f32,
    disk_total_gb: f32,
    core_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MetricKind {
    Cpu,
    Memory,
    Disk,
    Power,
}

pub struct HardwareWidget {
    stats: HardwareSnapshot,
    history: HardwareHistory,
    extra: ExtraHardwareInfo,
    core_history: Vec<Vec<f32>>,
    prev_cores: Vec<(u64, u64)>,
    hovered_metric: Option<MetricKind>,
    cpu_expanded: bool,
    cpu_expand_progress: f32,
    cpu_anim_gen: u64,
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

fn read_core_times() -> Vec<(u64, u64)> {
    let Ok(content) = fs::read_to_string("/proc/stat") else {
        return Vec::new();
    };
    content
        .lines()
        .filter(|line| {
            let mut parts = line.split_whitespace();
            matches!(parts.next(), Some(name) if name.starts_with("cpu") && name.len() > 3)
        })
        .filter_map(|line| {
            let nums: Vec<u64> = line
                .split_whitespace()
                .skip(1)
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() < 4 {
                return None;
            }
            let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
            let total: u64 = nums.iter().sum();
            Some((total, idle))
        })
        .collect()
}

fn read_extra_info() -> ExtraHardwareInfo {
    let mut info = ExtraHardwareInfo::default();
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        let mut total_kb = 0.0_f32;
        let mut avail_kb = 0.0_f32;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0.0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0.0);
            }
        }
        info.mem_total_gb = total_kb / (1024.0 * 1024.0);
        info.mem_used_gb = (total_kb - avail_kb).max(0.0) / (1024.0 * 1024.0);
    }
    if let Ok(out) = Command::new("df").args(["-B1", "/"]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = text.lines().nth(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 3 {
                let total_b = cols[1].parse::<f64>().unwrap_or(0.0);
                let used_b = cols[2].parse::<f64>().unwrap_or(0.0);
                info.disk_total_gb = (total_b / 1_073_741_824.0) as f32;
                info.disk_used_gb = (used_b / 1_073_741_824.0) as f32;
            }
        }
    }
    info.core_count = read_core_times().len();
    info
}

fn core_color(index: usize) -> gpui::Rgba {
    const PALETTE: [u32; 8] = [
        0x89b4fa, 0xcba6f7, 0x94e2d5, 0xf9e2af, 0xf38ba8, 0xa6e3a1, 0xfab387, 0x74c7ec,
    ];
    rgb(PALETTE[index % PALETTE.len()])
}

fn draw_ring_arc(
    center: gpui::Point<gpui::Pixels>,
    radius: f32,
    start_angle: f32,
    sweep: f32,
    stroke: f32,
    color: gpui::Rgba,
    window: &mut Window,
) {
    let segments = 36usize;
    if sweep <= 0.0 {
        return;
    }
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

/// Draws a radial history trace inside the circle: the newest sample starts at
/// the outer ring edge at the current value's angle, and older samples spiral
/// inward toward the center as time progresses.
fn draw_radial_history(
    center: gpui::Point<gpui::Pixels>,
    outer_radius: f32,
    history: &[f32],
    accent: gpui::Rgba,
    window: &mut Window,
) {
    let len = history.len();
    if len < 2 {
        return;
    }
    let inner_r = outer_radius - 3.5;
    let denom = (len - 1).max(1) as f32;

    // Draw segment-by-segment so alpha fades gently toward the center.
    for i in 1..len {
        let age_prev = (len - 1 - (i - 1)) as f32 / denom;
        let age_curr = (len - 1 - i) as f32 / denom;
        let r_prev = inner_r * (1.0 - age_prev * 0.88);
        let r_curr = inner_r * (1.0 - age_curr * 0.88);
        let a_prev = -PI / 2.0 + 2.0 * PI * history[i - 1].clamp(0.0, 1.0);
        let a_curr = -PI / 2.0 + 2.0 * PI * history[i].clamp(0.0, 1.0);

        let p0 = point(
            center.x + px(r_prev * a_prev.cos()),
            center.y + px(r_prev * a_prev.sin()),
        );
        let p1 = point(
            center.x + px(r_curr * a_curr.cos()),
            center.y + px(r_curr * a_curr.sin()),
        );

        let mut builder = PathBuilder::stroke(px(1.25));
        builder.move_to(p0);
        builder.line_to(p1);
        if let Ok(path) = builder.build() {
            let mut seg_color = accent;
            seg_color.a = (1.0 - age_curr * 0.72).clamp(0.18, 0.9);
            window.paint_path(path, seg_color);
        }
    }
}

impl HardwareWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        stats: HardwareSnapshot,
        history: HardwareHistory,
        flush_right: bool,
    ) -> Self {
        let prev_cores = read_core_times();
        let extra = read_extra_info();
        let core_history = vec![Vec::new(); prev_cores.len()];

        let mut this = Self {
            stats,
            history,
            extra,
            core_history,
            prev_cores,
            hovered_metric: None,
            cpu_expanded: false,
            cpu_expand_progress: 0.0,
            cpu_anim_gen: 0,
            mouse_down: false,
            swipe_start: None,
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

        // Live 1s poll for per-core CPU history and memory/disk details
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(1))
                .await;
            let (curr_cores, extra) = cx
                .background_executor()
                .spawn(async move { (read_core_times(), read_extra_info()) })
                .await;
            let ok = this
                .update(cx, |this, cx| {
                    if this.core_history.len() != curr_cores.len() {
                        this.core_history = vec![Vec::new(); curr_cores.len()];
                    }
                    for (i, &(total, idle)) in curr_cores.iter().enumerate() {
                        let usage = if let Some(&(pt, pi)) = this.prev_cores.get(i) {
                            let dt = total.saturating_sub(pt);
                            let di = idle.saturating_sub(pi);
                            if dt > 0 {
                                ((dt.saturating_sub(di)) as f32 / dt as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            }
                        } else {
                            0.0
                        };
                        push_capped(&mut this.core_history[i], usage, HISTORY_LEN);
                    }
                    this.prev_cores = curr_cores;
                    this.extra = extra;
                    cx.notify();
                })
                .is_ok();
            if !ok {
                break;
            }
        })
        .detach();

        this
    }

    pub fn update_stats(
        &mut self,
        stats: HardwareSnapshot,
        history: HardwareHistory,
        cx: &mut Context<Self>,
    ) {
        self.stats = stats;
        self.history = history;
        cx.notify();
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

    fn current_width(&self) -> f32 {
        (HARDWARE_WIDGET_WIDTH + CPU_GRAPH_EXTRA_WIDTH * self.cpu_expand_progress).round()
    }

    pub fn toggle_cpu_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cpu_expanded = !self.cpu_expanded;
        self.cpu_anim_gen = self.cpu_anim_gen.wrapping_add(1);
        let gen = self.cpu_anim_gen;
        let expanding = self.cpu_expanded;
        let start = self.cpu_expand_progress;
        let target = if expanding { 1.0 } else { 0.0 };
        let start_time = Instant::now();

        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(8))
                .await;
            let raw_t = (start_time.elapsed().as_secs_f32()
                / CPU_GRAPH_ANIM_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
            let eased = if expanding {
                macos_swipe_ease(raw_t)
            } else {
                close_ease(raw_t)
            };
            let progress = start + (target - start) * eased;
            let done = raw_t >= 1.0;

            let keep_going = match this.update_in(cx, |this, _window, cx| {
                if this.cpu_anim_gen != gen {
                    return false;
                }
                this.cpu_expand_progress = if done { target } else { progress };
                if anim_debug_enabled() {
                    println!(
                        "[HW-ANIM] expanding={} raw_t={:.3} progress={:.3} width={:.1} done={}",
                        expanding,
                        raw_t,
                        this.cpu_expand_progress,
                        this.current_width(),
                        done
                    );
                }
                cx.notify();
                !done
            }) {
                Ok(cont) => cont,
                Err(_) => false,
            };
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn render_ring_card(
        &self,
        id: &'static str,
        kind: MetricKind,
        label: String,
        value_text: String,
        pct: u32,
        accent: gpui::Rgba,
        radial_history: Vec<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_hovered =
            self.hovered_metric == Some(kind) || (kind == MetricKind::Cpu && self.cpu_expanded);
        let ratio = (pct.min(100) as f32) / 100.0;
        let ring_size = 54.0;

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
                rgba(0xffffff14)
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
                    .size(px(ring_size))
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
                                    rgba(0xffffff1f),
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
                            .text_color(rgb(0xffffff))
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
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_cpu_graph(window, cx);
                }));
        }

        card
    }

    fn render_cpu_graph(&self) -> impl IntoElement {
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
            .border_color(rgba(0xffffff1a))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffffffcc))
                            .child(format!("Per-core ({cores})")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgba(0xffffff80))
                            .child("30s"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .rounded(px(6.))
                    .bg(rgba(0xffffff0f))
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

    fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.mouse_down = false;
        let Some((start_y, _started_at)) = self.swipe_start.take() else {
            return;
        };
        if crate::ui::finish_swipe_close(start_y, y) {
            self.start_close(window, cx);
        } else {
            cx.notify();
        }
    }
}

impl Render for HardwareWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                        rgb(0x89b4fa),
                        self.history.cpu.clone(),
                        cx,
                    ))
                    .child(self.render_ring_card(
                        "hw-mem",
                        MetricKind::Memory,
                        if self.extra.mem_total_gb > 0.0 {
                            format!("{:.1}/{:.1}G Mem", self.extra.mem_used_gb, self.extra.mem_total_gb)
                        } else {
                            "Mem".to_string()
                        },
                        format!("{}%", self.stats.mem_pct),
                        self.stats.mem_pct,
                        rgb(0xcba6f7),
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
                        rgb(0x94e2d5),
                        Vec::new(),
                        cx,
                    ))
                    .child(self.render_ring_card(
                        "hw-power",
                        MetricKind::Power,
                        "Power".to_string(),
                        power_text,
                        power_pct,
                        rgb(0xf9e2af),
                        self.history.power.clone(),
                        cx,
                    )),
            );

        let body = div()
            .id("hardware-widget-root")
            .w_full()
            .h(px(HARDWARE_WIDGET_HEIGHT))
            .overflow_hidden()
            .flex()
            .flex_row()
            .justify_end()
            .items_stretch()
            .when(self.flush_right, |el| el.rounded_bl(px(12.)))
            .when(!self.flush_right, |el| el.rounded_b(px(12.)))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.mouse_down = true;
                    this.swipe_start = Some((event.position.y.as_f32(), Instant::now()));
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                if !this.mouse_down || event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let Some((start_y, _)) = this.swipe_start else {
                    return;
                };
                let y = event.position.y.as_f32();
                let h = window.viewport_size().height.as_f32();
                if crate::ui::update_swipe_close_drag(start_y, y, h) {
                    cx.notify();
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
            .when(self.cpu_expand_progress > 0.001, |el| {
                el.child(
                    div()
                        .w(px((CPU_GRAPH_EXTRA_WIDTH * self.cpu_expand_progress).round()))
                        .h_full()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .overflow_hidden()
                        .child(self.render_cpu_graph()),
                )
            })
            .child(gauges);

        let fillet_extra = if self.flush_right { 36.0 } else { 72.0 };
        let inner = wrap_widget_animation_with_corners(
            "hardware-widget",
            self.close_started.is_some(),
            HARDWARE_WIDGET_HEIGHT,
            self.flush_right,
            body,
        );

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
