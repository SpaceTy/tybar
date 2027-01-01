mod dial;
mod input;
mod render;
mod state;
mod world_picker;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Bounds, Context, FocusHandle, Pixels, Subscription, Window};

use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, ProgressAnimator};

pub use state::{
    filtered_regions, read_world_clock, spawn_timer_sound_loop, stop_timer_sound,
    time_widget_height, TimerState, WorldClockReading, TIME_WIDGET_WIDTH,
};

const PICKER_OPEN_DURATION: Duration = Duration::from_millis(260);
const PICKER_CLOSE_DURATION: Duration = Duration::from_millis(220);
const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(530);

pub struct TimeWidget {
    pub(super) timer: Arc<Mutex<TimerState>>,
    pub(super) world_tz: Arc<Mutex<String>>,
    pub(super) world_reading: WorldClockReading,
    pub(super) picker_open: bool,
    pub(super) picker_anim: ProgressAnimator,
    last_requested_height: f32,
    pub(super) search_query: String,
    pub(super) search_focused: bool,
    pub(super) cursor_visible: bool,
    cursor_blink_gen: u64,
    pub(super) hovered_id: Option<&'static str>,
    pub(super) hovered_region: Option<&'static str>,
    pub(super) dial_bounds: Arc<Mutex<Option<Bounds<Pixels>>>>,
    pub(super) dial_dragging: bool,
    pub(super) dial_last_angle: f32,
    pub(super) dial_accum_secs: f32,
    pub(super) popup: PopupLifecycle,
    pub(super) focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for TimeWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl TimeWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        timer: Arc<Mutex<TimerState>>,
        world_tz: Arc<Mutex<String>>,
        corners: PopupCorners,
        close_on_unfocus: bool,
    ) -> Self {
        let tz = world_tz
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "America/New_York".to_string());
        let world_reading = read_world_clock(&tz);
        let focus_handle = cx.focus_handle();

        let mut this = Self {
            timer,
            world_tz,
            world_reading,
            picker_open: false,
            picker_anim: ProgressAnimator::new(0.0),
            last_requested_height: time_widget_height(false, 0),
            search_query: String::new(),
            search_focused: false,
            cursor_visible: false,
            cursor_blink_gen: 0,
            hovered_id: None,
            hovered_region: None,
            dial_bounds: Arc::new(Mutex::new(None)),
            dial_dragging: false,
            dial_last_angle: 0.0,
            dial_accum_secs: 0.0,
            popup: PopupLifecycle::new(window, corners).with_close_on_unfocus(close_on_unfocus),
            focus_handle,
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));

        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let keep_going = this
                .update(cx, |this, cx| {
                    if this.popup.is_closing() {
                        return false;
                    }
                    let timer_running = this.timer.lock().map(|t| t.running).unwrap_or(false);
                    let tz = this
                        .world_tz
                        .lock()
                        .map(|s| s.clone())
                        .unwrap_or_else(|_| "America/New_York".to_string());
                    let reading = read_world_clock(&tz);
                    let clock_changed = reading != this.world_reading;
                    if clock_changed {
                        this.world_reading = reading;
                    }
                    if timer_running || clock_changed {
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();

        this
    }

    pub fn set_close_on_unfocus(&mut self, value: bool) {
        self.popup.set_close_on_unfocus(value);
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub(super) fn current_height_for_rows(&self, rows: usize) -> f32 {
        let base = time_widget_height(false, 0);
        let progress = self.picker_anim.value();
        if progress <= 0.0 {
            return base;
        }
        let expanded = time_widget_height(true, rows);
        (base + (expanded - base) * progress).round()
    }

    pub(super) fn resize_to_height(&mut self, height: f32, window: &mut Window) {
        if (height - self.last_requested_height).abs() > 0.5 {
            self.last_requested_height = height;
            let fillet_extra = self.popup.corners.extra_width();
            window.resize(size(px(TIME_WIDGET_WIDTH + fillet_extra), px(height)));
        }
    }

    pub(super) fn resize_to_content(&mut self, window: &mut Window) {
        let h = self.current_height_for_rows(filtered_regions(&self.search_query).len());
        self.resize_to_height(h, window);
    }

    pub(super) fn animate_picker_to(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = if open { 1.0 } else { 0.0 };
        let duration = if open { PICKER_OPEN_DURATION } else { PICKER_CLOSE_DURATION };
        self.picker_anim.animate_to(target, duration, open, window, cx);
        if !self.picker_anim.is_animating() {
            self.resize_to_content(window);
        }
    }

    fn start_cursor_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor_blink_gen = self.cursor_blink_gen.wrapping_add(1);
        let gen = self.cursor_blink_gen;
        self.cursor_visible = true;
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(CURSOR_BLINK_INTERVAL).await;
            let keep_going = this
                .update(cx, |this, cx| {
                    if this.cursor_blink_gen != gen || !this.search_focused || !this.picker_open {
                        return false;
                    }
                    this.cursor_visible = !this.cursor_visible;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_focused = true;
        self.focus_handle.focus(window, cx);
        self.start_cursor_blink(window, cx);
        cx.notify();
    }

    pub(super) fn unfocus_search(&mut self, cx: &mut Context<Self>) {
        if self.search_focused || self.cursor_visible {
            self.search_focused = false;
            self.cursor_visible = false;
            self.cursor_blink_gen = self.cursor_blink_gen.wrapping_add(1);
            cx.notify();
        }
    }

    pub(super) fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker_open = !self.picker_open;
        if self.picker_open {
            self.search_query.clear();
            self.focus_search(window, cx);
        } else {
            self.unfocus_search(cx);
        }
        self.animate_picker_to(self.picker_open, window, cx);
        cx.notify();
    }

    pub(super) fn select_region(&mut self, tz: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(mut guard) = self.world_tz.lock() {
            *guard = tz.to_string();
        }
        self.world_reading = read_world_clock(tz);
        self.picker_open = false;
        self.search_query.clear();
        self.unfocus_search(cx);
        self.animate_picker_to(false, window, cx);
        let tz_owned = tz.to_string();
        cx.background_executor()
            .spawn(async move {
                let mut cfg = crate::config::Config::load();
                cfg.world_clock_tz = tz_owned;
                let _ = cfg.save();
            })
            .detach();
        cx.notify();
    }
}
