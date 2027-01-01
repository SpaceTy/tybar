mod graph;
mod metrics;
mod render;

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Subscription, Window};

use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, ProgressAnimator};

pub use metrics::{HardwareHistory, HardwareSnapshot, HISTORY_LEN};
use metrics::{push_capped, read_core_times, read_extra_info, ExtraHardwareInfo};

pub const HARDWARE_WIDGET_WIDTH: f32 = 166.0;
pub const HARDWARE_WIDGET_HEIGHT: f32 = 168.0;
pub const CPU_GRAPH_EXTRA_WIDTH: f32 = 180.0;
const CPU_GRAPH_ANIM_DURATION: Duration = Duration::from_millis(260);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MetricKind {
    Cpu,
    Memory,
    Disk,
    Power,
}

pub struct HardwareWidget {
    stats: HardwareSnapshot,
    history: HardwareHistory,
    extra: ExtraHardwareInfo,
    core_history: Arc<Vec<Vec<f32>>>,
    prev_cores: Vec<(u64, u64)>,
    hovered_metric: Option<MetricKind>,
    cpu_expanded: bool,
    cpu_anim: ProgressAnimator,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for HardwareWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl HardwareWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        stats: HardwareSnapshot,
        history: HardwareHistory,
        corners: PopupCorners,
    ) -> Self {
        let prev_cores = read_core_times();
        let extra = read_extra_info(prev_cores.len());
        let core_history = Arc::new(vec![Vec::new(); prev_cores.len()]);

        let mut this = Self {
            stats,
            history,
            extra,
            core_history,
            prev_cores,
            hovered_metric: None,
            cpu_expanded: false,
            cpu_anim: ProgressAnimator::new(0.0),
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };
        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));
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

        cx.spawn(async move |this, cx| {
            let (curr_cores, extra) = cx
                .background_executor()
                .spawn(async move {
                    let cores = read_core_times();
                    let extra = read_extra_info(cores.len());
                    (cores, extra)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let core_hist = Arc::make_mut(&mut this.core_history);
                if core_hist.len() != curr_cores.len() {
                    *core_hist = vec![Vec::new(); curr_cores.len()];
                }
                for (i, &(total, idle)) in curr_cores.iter().enumerate() {
                    let usage = this
                        .prev_cores
                        .get(i)
                        .map(|&(pt, pi)| {
                            let dt = total.saturating_sub(pt);
                            let di = idle.saturating_sub(pi);
                            if dt > 0 {
                                ((dt.saturating_sub(di)) as f32 / dt as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            }
                        })
                        .unwrap_or(0.0);
                    push_capped(&mut core_hist[i], usage, HISTORY_LEN);
                }
                this.prev_cores = curr_cores;
                this.extra = extra;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub(super) fn current_width(&self) -> f32 {
        (HARDWARE_WIDGET_WIDTH + CPU_GRAPH_EXTRA_WIDTH * self.cpu_anim.value()).round()
    }

    pub fn toggle_cpu_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cpu_expanded = !self.cpu_expanded;
        let expanding = self.cpu_expanded;
        let target = if expanding { 1.0 } else { 0.0 };
        self.cpu_anim
            .animate_to(target, CPU_GRAPH_ANIM_DURATION, expanding, window, cx);
    }
}
