use std::time::{Duration, Instant};

use gpui::Context;

use crate::ui::time_window::{spawn_timer_sound_loop, stop_timer_sound};

use super::system::{read_cpu_usage, read_mem_usage};
use super::TopBar;

impl TopBar {
    pub(super) fn spawn_polling_loops(&self, start: Instant, cx: &mut Context<Self>) {
        let initial_prev_cpu = self.prev_cpu;
        cx.spawn(async move |this, cx| {
            let mut prev_cpu = initial_prev_cpu;
            let mut first = true;
            loop {
                let poll_start = Instant::now();
                let (clock, cpu_pct, mem_pct, next_prev) = cx
                    .background_executor()
                    .spawn(async move {
                        let clock = crate::sysmon::read_local_clock();
                        let mut p = prev_cpu;
                        let cpu_pct = read_cpu_usage(&mut p);
                        let mem_pct = read_mem_usage();
                        (clock, cpu_pct, mem_pct, p)
                    })
                    .await;
                if first {
                    println!(
                        "[SPEED] first fast poll took {:.2?} (t+{:.2?})",
                        poll_start.elapsed(),
                        start.elapsed()
                    );
                    first = false;
                }
                prev_cpu = next_prev;
                let ok = this
                    .update(cx, |this, cx| {
                        let mut bar_dirty = false;
                        if this.state.clock != clock {
                            this.state.clock = clock;
                            bar_dirty = true;
                        }
                        let timer_finished = this
                            .timer_state
                            .lock()
                            .map(|mut timer| timer.tick())
                            .unwrap_or(false);
                        if timer_finished {
                            stop_timer_sound(&this.timer_sound_child);
                            if let Some(child) =
                                spawn_timer_sound_loop(&this.config.timer_sound)
                            {
                                if let Ok(mut guard) = this.timer_sound_child.lock() {
                                    *guard = Some(child);
                                }
                            }
                            this.timer_alerting = true;
                            this.open_time_widget_pinned(cx);
                            bar_dirty = true;
                        }
                        let hw_changed =
                            this.state.cpu_pct != cpu_pct || this.state.mem_pct != mem_pct;
                        this.state.cpu_pct = cpu_pct;
                        this.state.mem_pct = mem_pct;
                        this.hardware_history
                            .push(cpu_pct, mem_pct, &this.state.power_watts);
                        if this.hardware_expanded && hw_changed {
                            bar_dirty = true;
                        }
                        if let Some(handle) = &this.hw_window {
                            let snapshot = this.hardware_snapshot();
                            let history = this.hardware_history.clone();
                            if handle
                                .update(cx, |w, _, cx| w.update_stats(snapshot, history, cx))
                                .is_err()
                            {
                                this.hw_window = None;
                            }
                        }
                        if let Ok(guard) = this.updates_state.lock() {
                            if guard.fetched {
                                let count = guard.updates.len() as u32;
                                if this.state.updates != count {
                                    this.state.updates = count;
                                    bar_dirty = true;
                                }
                            }
                            if guard.needs_attention() {
                                bar_dirty = true;
                            }
                        }
                        this.prev_cpu = prev_cpu;
                        if bar_dirty {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let mut first = true;
            loop {
                let poll_start = Instant::now();
                let ((pct, charging, plugged), disk_pct, power_watts) = cx
                    .background_executor()
                    .spawn(async move {
                        (
                            crate::battery::read_battery_sysfs(),
                            crate::sysmon::read_root_disk_stats().2,
                            crate::battery::read_power_watts_sysfs(),
                        )
                    })
                    .await;
                if first {
                    println!(
                        "[SPEED] first slow poll took {:.2?} (t+{:.2?})",
                        poll_start.elapsed(),
                        start.elapsed()
                    );
                    first = false;
                }
                let ok = this
                    .update(cx, |this, cx| {
                        let bat_changed = this.state.battery_pct != pct
                            || this.state.battery_charging != charging
                            || this.state.battery_plugged != plugged;
                        let hw_changed = this.state.disk_pct != disk_pct
                            || this.state.power_watts != power_watts;
                        this.state.battery_pct = pct;
                        this.state.battery_charging = charging;
                        this.state.battery_plugged = plugged;
                        this.state.disk_pct = disk_pct;
                        this.state.power_watts = power_watts;
                        if bat_changed || (this.hardware_expanded && hw_changed) {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }
        })
        .detach();

        cx.spawn(async move |_this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let speed = crate::config::rotate_accent_hue_speed();
            if speed > 0.0 {
                crate::config::rotate_accent_hue_step(speed * 0.05);
                let _ = cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();

        cx.spawn(async move |_this, cx| loop {
            cx.background_executor()
                .spawn(async move {
                    let (pct, _, _) = crate::battery::read_battery_sysfs();
                    crate::battery::append_sample(pct);
                })
                .await;
            cx.background_executor().timer(Duration::from_secs(60)).await;
        })
        .detach();

        let updates_state_for_poll = self.updates_state.clone();
        cx.spawn(async move |this, cx| loop {
            let list = cx
                .background_executor()
                .spawn(async move { crate::ui::updates_window::fetch_pending_updates() })
                .await;
            let count = list.len() as u32;
            if let Ok(mut guard) = updates_state_for_poll.lock() {
                if matches!(guard.phase, crate::ui::updates_window::UpdatePhase::Idle) {
                    guard.updates = list;
                    guard.fetched = true;
                    guard.bump();
                }
            }
            let ok = this
                .update(cx, |this, cx| {
                    if this.state.updates != count {
                        this.state.updates = count;
                        cx.notify();
                    }
                })
                .is_ok();
            if !ok {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_secs(900))
                .await;
        })
        .detach();
    }
}
