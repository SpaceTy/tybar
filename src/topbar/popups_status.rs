use gpui::{AppContext, Context, MouseDownEvent, Window};

use crate::ui::popup::{right_aligned_placement, PopupCorners};
use crate::ui::power_window::{PowerWidget, POWER_WIDGET_WIDTH};
use crate::ui::sound_window::{SoundWidget, SOUND_WIDGET_WIDTH};
use crate::ui::time_window::{TimeWidget, TIME_WIDGET_WIDTH};
use crate::ui::updates_window::{UpdatesWidget, UPDATES_WIDGET_WIDTH};

use super::TopBar;

impl TopBar {
    pub(super) fn open_time_widget_pinned(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = &self.time_window {
            if handle
                .update(cx, |widget, _, cx| {
                    widget.set_close_on_unfocus(false);
                    cx.notify();
                })
                .is_ok()
            {
                return;
            }
            self.time_window = None;
        }
        let (right_margin, corners) = self
            .positions
            .get("clock")
            .map(|pos| right_aligned_placement(pos.right_distance, TIME_WIDGET_WIDTH))
            .unwrap_or((24.0, PopupCorners::Both));
        let options = crate::build_time_window_options(cx, Some(right_margin), corners);
        let timer = self.timer_state.clone();
        let world_tz = self.world_clock_tz.clone();
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TimeWidget::new(window, cx, timer, world_tz, corners, false))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.time_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn toggle_time_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.time_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("clock", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, TIME_WIDGET_WIDTH);
        let options = crate::build_time_window_options(cx, Some(right_margin), corners);
        let timer = self.timer_state.clone();
        let world_tz = self.world_clock_tz.clone();
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TimeWidget::new(window, cx, timer, world_tz, corners, true))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.time_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn toggle_updates_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.updates_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("updates", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, UPDATES_WIDGET_WIDTH);
        let initial_count = {
            let guard = self.updates_state.lock().unwrap();
            if guard.fetched {
                guard.updates.len()
            } else {
                self.state.updates as usize
            }
        };
        let options =
            crate::build_updates_window_options(cx, initial_count, Some(right_margin), corners);
        let shared_state = self.updates_state.clone();
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| UpdatesWidget::new(window, cx, shared_state, corners))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.updates_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn toggle_power_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.power_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("exit", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, POWER_WIDGET_WIDTH);
        let has_kbd = crate::brightness::BrightnessService::has_kbd_brightness();
        let options = crate::build_power_window_options(cx, Some(right_margin), corners, has_kbd);
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| PowerWidget::new(window, cx, corners, has_kbd))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.power_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn toggle_sound_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.sound_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("audio", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, SOUND_WIDGET_WIDTH);
        let (initial_vol, initial_muted) = (self.state.volume_pct as f64, self.state.volume_muted);
        cx.spawn_in(window, async move |this, cx| {
            let (sinks, sources) = cx
                .background_executor()
                .spawn(async move {
                    (
                        crate::audio::AudioService::list_sinks().unwrap_or_default(),
                        crate::audio::AudioService::list_sources().unwrap_or_default(),
                    )
                })
                .await;
            let open_task = this.update_in(cx, |this, _, cx| {
                if this.sound_window.is_some() {
                    return None;
                }
                let options = crate::build_sound_window_options(
                    cx,
                    Some(right_margin),
                    corners,
                    sinks.len(),
                    sources.len(),
                );
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        SoundWidget::new(
                            window,
                            cx,
                            sinks,
                            sources,
                            initial_vol,
                            initial_muted,
                            corners,
                        )
                    })
                }))
            });
            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| this.sound_window = Some(handle));
                }
            }
        })
        .detach();
    }
}
