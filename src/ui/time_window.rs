use std::f32::consts::PI;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, rgba, size, Bounds, Context, FocusHandle, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels,
    Render, Subscription, Window,
};

use crate::ui::popup::{PopupCorners, PopupLifecycle, ProgressAnimator};

const PICKER_OPEN_DURATION: Duration = Duration::from_millis(260);
const PICKER_CLOSE_DURATION: Duration = Duration::from_millis(220);
const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(530);

pub const TIME_WIDGET_WIDTH: f32 = 256.0;
pub const TIME_PADDING: f32 = 12.0;
pub const TIME_GAP: f32 = 8.0;
pub const TIME_DIVIDER_HEIGHT: f32 = 1.0;
pub const TIME_DIAL_SIZE: f32 = 136.0;
pub const TIME_TIMER_CONTROLS_HEIGHT: f32 = 26.0;
pub const TIME_TIMER_SECTION_HEIGHT: f32 = TIME_DIAL_SIZE + TIME_GAP + TIME_TIMER_CONTROLS_HEIGHT;
pub const TIME_WORLD_HEADER_HEIGHT: f32 = 20.0;
pub const TIME_WORLD_DISPLAY_HEIGHT: f32 = 44.0;
pub const TIME_PICKER_SEARCH_HEIGHT: f32 = 28.0;
pub const TIME_PICKER_ROW_HEIGHT: f32 = 28.0;
pub const TIME_PICKER_MAX_ROWS: usize = 5;

const SECS_PER_ROTATION: f32 = 15.0 * 60.0;

pub const WORLD_CLOCK_REGIONS: &[(&str, &str)] = &[
    ("New York", "America/New_York"),
    ("San Francisco", "America/Los_Angeles"),
    ("Toronto", "America/Toronto"),
    ("São Paulo", "America/Sao_Paulo"),
    ("London", "Europe/London"),
    ("Paris", "Europe/Paris"),
    ("Berlin", "Europe/Berlin"),
    ("UTC", "UTC"),
    ("Dubai", "Asia/Dubai"),
    ("Mumbai", "Asia/Kolkata"),
    ("Singapore", "Asia/Singapore"),
    ("Hong Kong", "Asia/Hong_Kong"),
    ("Tokyo", "Asia/Tokyo"),
    ("Seoul", "Asia/Seoul"),
    ("Sydney", "Australia/Sydney"),
];

#[derive(Debug, Clone)]
pub struct TimerState {
    pub total_secs: u64,
    pub remaining_secs: u64,
    pub running: bool,
    pub finished: bool,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            total_secs: 300,
            remaining_secs: 300,
            running: false,
            finished: false,
        }
    }
}

impl TimerState {
    pub fn set_duration(&mut self, secs: u64) {
        self.total_secs = secs;
        self.remaining_secs = secs;
        self.running = false;
        self.finished = false;
    }

    pub fn toggle_running(&mut self) {
        if self.finished || self.remaining_secs == 0 {
            self.remaining_secs = self.total_secs;
            self.finished = false;
            self.running = true;
        } else {
            self.running = !self.running;
        }
    }

    pub fn reset(&mut self) {
        self.remaining_secs = self.total_secs;
        self.running = false;
        self.finished = false;
    }

    /// Advances the timer by 1 second. Returns `true` if it just finished.
    pub fn tick(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if self.remaining_secs > 1 {
            self.remaining_secs -= 1;
            false
        } else {
            self.remaining_secs = 0;
            self.running = false;
            self.finished = true;
            true
        }
    }

    pub fn formatted(&self) -> String {
        format_duration(self.remaining_secs)
    }
}

pub fn format_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn region_label(tz: &str) -> String {
    for (name, id) in WORLD_CLOCK_REGIONS {
        if *id == tz {
            return (*name).to_string();
        }
    }
    tz.rsplit('/').next().unwrap_or(tz).replace('_', " ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldClockReading {
    pub time: String,
    pub meta: String,
}

pub fn read_world_clock(tz: &str) -> WorldClockReading {
    let (time, meta) = crate::sysmon::read_world_clock(tz);
    WorldClockReading { time, meta }
}

#[allow(dead_code)]
pub fn notify_timer_finished(message: &str) {
    let msg = if message.trim().is_empty() {
        "Your quick timer is up."
    } else {
        message
    };
    let _ = Command::new("notify-send")
        .args(["Timer finished", msg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn spawn_timer_sound_loop(sound: &str) -> Option<std::process::Child> {
    use std::os::unix::process::CommandExt;

    let sound_path = sound.trim();
    if sound_path.is_empty() {
        return None;
    }
    let script = "while true; do \
                    if command -v pw-play >/dev/null 2>&1; then pw-play \"$1\"; \
                    elif command -v paplay >/dev/null 2>&1; then paplay \"$1\"; \
                    elif command -v aplay >/dev/null 2>&1; then aplay \"$1\"; \
                    else break; fi; \
                    sleep 0.6; \
                  done";
    Command::new("sh")
        .args(["-c", script, "_", sound_path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()
}

pub fn stop_timer_sound(sound_child: &Arc<Mutex<Option<std::process::Child>>>) {
    if let Ok(mut guard) = sound_child.lock() {
        if let Some(mut child) = guard.take() {
            let pgid = format!("-{}", child.id());
            let _ = Command::new("kill")
                .args(["-TERM", "--", &pgid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
        }
    }
}

pub fn filtered_regions(query: &str) -> Vec<(&'static str, &'static str)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return WORLD_CLOCK_REGIONS.to_vec();
    }
    WORLD_CLOCK_REGIONS
        .iter()
        .copied()
        .filter(|(name, id)| name.to_lowercase().contains(&q) || id.to_lowercase().contains(&q))
        .collect()
}

pub fn time_widget_height(picker_open: bool, visible_rows: usize) -> f32 {
    let base = TIME_PADDING * 2.0
        + TIME_TIMER_SECTION_HEIGHT
        + TIME_GAP
        + TIME_DIVIDER_HEIGHT
        + TIME_GAP
        + TIME_WORLD_HEADER_HEIGHT
        + TIME_GAP
        + TIME_WORLD_DISPLAY_HEIGHT;
    if !picker_open {
        return base.round();
    }
    let rows = visible_rows.max(1).min(TIME_PICKER_MAX_ROWS) as f32;
    let picker = TIME_GAP + TIME_PICKER_SEARCH_HEIGHT + TIME_GAP + rows * TIME_PICKER_ROW_HEIGHT;
    (base + picker).round()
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

fn angle_from_top(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let raw = (y - cy).atan2(x - cx) + PI / 2.0;
    raw.rem_euclid(2.0 * PI)
}

fn shortest_angle_delta(prev: f32, curr: f32) -> f32 {
    let mut delta = curr - prev;
    while delta > PI {
        delta -= 2.0 * PI;
    }
    while delta <= -PI {
        delta += 2.0 * PI;
    }
    delta
}

pub struct TimeWidget {
    timer: Arc<Mutex<TimerState>>,
    world_tz: Arc<Mutex<String>>,
    world_reading: WorldClockReading,
    picker_open: bool,
    picker_anim: ProgressAnimator,
    last_requested_height: f32,
    search_query: String,
    search_focused: bool,
    cursor_visible: bool,
    cursor_blink_gen: u64,
    hovered_id: Option<&'static str>,
    hovered_region: Option<&'static str>,
    dial_bounds: Arc<Mutex<Option<Bounds<Pixels>>>>,
    dial_dragging: bool,
    dial_last_angle: f32,
    dial_accum_secs: f32,
    popup: PopupLifecycle,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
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
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        // Live 1s refresh: ZERO subprocesses, and only redraws when the timer is
        // actively running or the world clock minute actually changed.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(1))
                .await;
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

    fn current_height_for_rows(&self, rows: usize) -> f32 {
        let base = time_widget_height(false, 0);
        let progress = self.picker_anim.value();
        if progress <= 0.0 {
            return base;
        }
        let expanded = time_widget_height(true, rows);
        (base + (expanded - base) * progress).round()
    }

    fn current_height(&self) -> f32 {
        let rows = filtered_regions(&self.search_query).len();
        self.current_height_for_rows(rows)
    }

    fn resize_to_height(&mut self, height: f32, window: &mut Window) {
        if (height - self.last_requested_height).abs() > 0.5 {
            self.last_requested_height = height;
            let fillet_extra = self.popup.corners.extra_width();
            window.resize(size(px(TIME_WIDGET_WIDTH + fillet_extra), px(height)));
        }
    }

    fn resize_to_content(&mut self, window: &mut Window) {
        let h = self.current_height();
        self.resize_to_height(h, window);
    }

    fn animate_picker_to(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = if open { 1.0 } else { 0.0 };
        let duration = if open {
            PICKER_OPEN_DURATION
        } else {
            PICKER_CLOSE_DURATION
        };
        self.picker_anim
            .animate_to(target, duration, open, window, cx);
        if !self.picker_anim.is_animating() {
            self.resize_to_content(window);
        }
    }

    fn start_cursor_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor_blink_gen = self.cursor_blink_gen.wrapping_add(1);
        let gen = self.cursor_blink_gen;
        self.cursor_visible = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(CURSOR_BLINK_INTERVAL)
                    .await;
                let keep_going = match this.update(cx, |this, cx| {
                    if this.cursor_blink_gen != gen || !this.search_focused || !this.picker_open {
                        return false;
                    }
                    this.cursor_visible = !this.cursor_visible;
                    cx.notify();
                    true
                }) {
                    Ok(v) => v,
                    Err(_) => false,
                };
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_focused = true;
        self.focus_handle.focus(window, cx);
        self.start_cursor_blink(window, cx);
        cx.notify();
    }

    fn unfocus_search(&mut self, cx: &mut Context<Self>) {
        if self.search_focused || self.cursor_visible {
            self.search_focused = false;
            self.cursor_visible = false;
            self.cursor_blink_gen = self.cursor_blink_gen.wrapping_add(1);
            cx.notify();
        }
    }

    fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn select_region(&mut self, tz: &'static str, window: &mut Window, cx: &mut Context<Self>) {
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

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.picker_open {
            if event.keystroke.key == "escape" {
                self.start_close(window, cx);
            }
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.picker_open = false;
                self.search_query.clear();
                self.unfocus_search(cx);
                self.animate_picker_to(false, window, cx);
                cx.notify();
            }
            "backspace" => {
                self.search_query.pop();
                self.focus_search(window, cx);
                self.resize_to_content(window);
                cx.notify();
            }
            "enter" => {
                if let Some((_, tz)) = filtered_regions(&self.search_query).first().copied() {
                    self.select_region(tz, window, cx);
                }
            }
            key if key.len() == 1 && !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt => {
                self.search_query.push_str(key);
                self.focus_search(window, cx);
                self.resize_to_content(window);
                cx.notify();
            }
            "space" => {
                self.search_query.push(' ');
                self.focus_search(window, cx);
                self.resize_to_content(window);
                cx.notify();
            }
            _ => {}
        }
    }

    fn start_dial_drag(&mut self, pos: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.dial_bounds.lock().ok().and_then(|b| *b);
        let Some(bounds) = bounds else {
            return;
        };
        let center = bounds.center();
        let angle = angle_from_top(
            pos.x.as_f32(),
            pos.y.as_f32(),
            center.x.as_f32(),
            center.y.as_f32(),
        );
        self.dial_dragging = true;
        self.dial_last_angle = angle;
        self.dial_accum_secs = self
            .timer
            .lock()
            .map(|t| t.remaining_secs as f32)
            .unwrap_or(0.0);
        cx.notify();
    }

    fn update_dial_drag(&mut self, pos: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if !self.dial_dragging {
            return;
        }
        let bounds = self.dial_bounds.lock().ok().and_then(|b| *b);
        let Some(bounds) = bounds else {
            return;
        };
        let center = bounds.center();
        let angle = angle_from_top(
            pos.x.as_f32(),
            pos.y.as_f32(),
            center.x.as_f32(),
            center.y.as_f32(),
        );
        let delta = shortest_angle_delta(self.dial_last_angle, angle);
        self.dial_last_angle = angle;

        let delta_secs = (delta / (2.0 * PI)) * SECS_PER_ROTATION;
        self.dial_accum_secs = (self.dial_accum_secs + delta_secs).max(0.0);
        // Snap to 15-second increments for crisp feel while allowing multiple rotations
        let snapped = ((self.dial_accum_secs / 15.0).round() * 15.0).max(0.0) as u64;
        if let Ok(mut t) = self.timer.lock() {
            if t.remaining_secs != snapped || t.running || t.finished {
                t.set_duration(snapped);
                cx.notify();
            }
        }
    }

    fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let was_dial_dragging = self.dial_dragging;
        self.dial_dragging = false;
        if was_dial_dragging {
            self.popup.set_mouse_down(false);
            self.popup.cancel_swipe();
            crate::ui::set_swipe_drag_y(None);
            return;
        }
        self.popup.on_pointer_up(y, window, cx);
    }
}

impl Render for TimeWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all_matches = filtered_regions(&self.search_query);
        let match_count = all_matches.len();

        if self.picker_anim.tick(window, cx).is_some() {
            let h = self.current_height_for_rows(match_count);
            self.resize_to_height(h, window);
        }

        let picker_progress = self.picker_anim.value();
        let current_height = self.current_height_for_rows(match_count);
        let timer_snapshot = self
            .timer
            .lock()
            .map(|t| t.clone())
            .unwrap_or_default();
        let current_tz = self
            .world_tz
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "America/New_York".to_string());
        let current_region = region_label(&current_tz);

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
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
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

                        // Base track
                        draw_arc(center, radius, -PI / 2.0, 2.0 * PI, 7.0, crate::config::text_color_alpha(0x1a), window);

                        // Minute tick marks (15 ticks per rotation, batched into 2 paths)
                        let mut major_ticks = PathBuilder::stroke(px(1.5));
                        let mut minor_ticks = PathBuilder::stroke(px(1.0));
                        for i in 0..15 {
                            let angle = -PI / 2.0 + (i as f32 / 15.0) * 2.0 * PI;
                            let is_major = i % 5 == 0;
                            let inner = radius - if is_major { 11.0 } else { 8.0 };
                            let outer = radius - 5.5;
                            let p0 = point(
                                center.x + px(inner * angle.cos()),
                                center.y + px(inner * angle.sin()),
                            );
                            let p1 = point(
                                center.x + px(outer * angle.cos()),
                                center.y + px(outer * angle.sin()),
                            );
                            let b = if is_major {
                                &mut major_ticks
                            } else {
                                &mut minor_ticks
                            };
                            b.move_to(p0);
                            b.line_to(p1);
                        }
                        if let Ok(path) = minor_ticks.build() {
                            window.paint_path(path, crate::config::text_color_alpha(0x28));
                        }
                        if let Ok(path) = major_ticks.build() {
                            window.paint_path(path, crate::config::text_color_alpha(0x66));
                        }

                        // Completed rotation ring underneath when >= 15m
                        if show_full_base {
                            let mut base_color = dial_accent;
                            base_color.a = 0.35;
                            draw_arc(center, radius, -PI / 2.0, 2.0 * PI, 7.0, base_color, window);
                        }

                        // Current partial rotation arc
                        draw_arc(
                            center,
                            radius,
                            -PI / 2.0,
                            2.0 * PI * partial_ratio,
                            7.0,
                            dial_accent,
                            window,
                        );

                        // Knob dot on current angle
                        let knob_x = center.x + px(radius * knob_angle.cos());
                        let knob_y = center.y + px(radius * knob_angle.sin());
                        let knob_r = 5.5;
                        let mut knob = PathBuilder::fill();
                        let segs = 20;
                        for i in 0..=segs {
                            let a = (i as f32 / segs as f32) * 2.0 * PI;
                            let p = point(knob_x + px(knob_r * a.cos()), knob_y + px(knob_r * a.sin()));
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

        let timer_section = div()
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
                                crate::config::color_alpha(crate::config::ColorKey::Power, 0x2e)
                            } else {
                                crate::config::color_alpha(crate::config::ColorKey::Success, 0x2e)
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
            );

        let world_header = div()
            .w_full()
            .h(px(TIME_WORLD_HEADER_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(crate::config::text_color_alpha(0x99))
                    .child("WORLD CLOCK"),
            )
            .child(
                div()
                    .id("world-change")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(crate::config::accent_color())
                    .bg(if self.hovered_id == Some("world-change") || self.picker_open {
                        crate::config::accent_color_alpha(0x22)
                    } else {
                        rgba(0x00000000)
                    })
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.hovered_id = if *hovered { Some("world-change") } else { None };
                        cx.notify();
                    }))
                    .child(if self.picker_open { "Done" } else { "Change" })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_picker(window, cx);
                    })),
            );

        let world_display = div()
            .id("world-display")
            .w_full()
            .h(px(TIME_WORLD_DISPLAY_HEIGHT))
            .px(px(8.))
            .rounded(px(8.))
            .bg(crate::config::text_color_alpha(0x0f))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .hover(|s| s.bg(crate::config::text_color_alpha(0x1a)))
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_picker(window, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(crate::config::text_color())
                            .child(current_region),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0x88))
                            .child(self.world_reading.meta.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(crate::config::clock_color())
                    .child(self.world_reading.time.clone()),
            );

        let matches: Vec<(&'static str, &'static str)> = all_matches
            .into_iter()
            .take(TIME_PICKER_MAX_ROWS)
            .collect();

        let cursor_visible = self.cursor_visible;
        let make_cursor_bar = || {
            div()
                .w(px(1.5))
                .h(px(13.))
                .rounded(px(1.))
                .bg(if cursor_visible {
                    crate::config::accent_color()
                } else {
                    rgba(0x00000000)
                })
        };

        let picker_rows_height = matches.len().max(1) as f32 * TIME_PICKER_ROW_HEIGHT;
        let picker_full_height = TIME_PICKER_SEARCH_HEIGHT + TIME_GAP + picker_rows_height;
        let picker_section = div()
            .w_full()
            .h(px((picker_full_height * picker_progress).max(0.0)))
            .flex_shrink_0()
            .overflow_hidden()
            .opacity(picker_progress)
            .flex()
            .flex_col()
            .gap(px(TIME_GAP))
            .child(
                div()
                    .id("world-search-field")
                    .w_full()
                    .h(px(TIME_PICKER_SEARCH_HEIGHT))
                    .flex_shrink_0()
                    .px(px(8.))
                    .rounded(px(6.))
                    .cursor_text()
                    .bg(crate::config::text_color_alpha(0x14))
                    .border_1()
                    .border_color(if self.search_focused {
                        crate::config::accent_color_alpha(0x88)
                    } else {
                        crate::config::text_color_alpha(0x14)
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_xs()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _event: &MouseDownEvent, window, cx| {
                            this.popup.set_mouse_down(true);
                            this.popup.cancel_swipe();
                            this.focus_search(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .when(self.search_query.is_empty(), |el| {
                        el.when(self.search_focused, |el| el.child(make_cursor_bar()))
                            .child(
                                div()
                                    .text_color(crate::config::text_color_alpha(0x66))
                                    .child("Type city or region…"),
                            )
                    })
                    .when(!self.search_query.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(crate::config::text_color())
                                .child(self.search_query.clone()),
                        )
                        .when(self.search_focused, |el| el.child(make_cursor_bar()))
                    }),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .when(matches.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .h(px(TIME_PICKER_ROW_HEIGHT))
                                .flex()
                                .items_center()
                                .px(px(8.))
                                .text_xs()
                                .text_color(crate::config::text_color_alpha(0x66))
                                .child("No matching regions"),
                        )
                    })
                    .children(matches.into_iter().map(|(name, tz)| {
                        let is_selected = tz == current_tz;
                        let is_hovered = self.hovered_region == Some(tz);
                        div()
                            .id(tz)
                            .w_full()
                            .h(px(TIME_PICKER_ROW_HEIGHT))
                            .px(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .bg(if is_selected {
                                crate::config::accent_color_alpha(0x26)
                            } else if is_hovered {
                                crate::config::text_color_alpha(0x14)
                            } else {
                                rgba(0x00000000)
                            })
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    this.hovered_region = Some(tz);
                                } else if this.hovered_region == Some(tz) {
                                    this.hovered_region = None;
                                }
                                cx.notify();
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_region(tz, window, cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(if is_selected {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if is_selected {
                                        crate::config::accent_color()
                                    } else {
                                        crate::config::text_color()
                                    })
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(crate::config::text_color_alpha(0x66))
                                    .child(tz),
                            )
                    })),
            );

        let body = self
            .popup
            .corners
            .apply_bottom_rounding(
                div()
                    .id("time-widget-root")
                    .track_focus(&self.focus_handle)
                    .w_full()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_start()
                    .gap(px(TIME_GAP))
                    .p(px(TIME_PADDING)),
            )
            .bg(crate::config::theme_color())
            .text_color(crate::config::text_color())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    this.popup.on_pointer_down(event.position.y.as_f32());
                    this.unfocus_search(cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.dial_dragging {
                    this.update_dial_drag(event.position, cx);
                    return;
                }
                let h = window.viewport_size().height.as_f32();
                this.popup.on_pointer_move(event, h, cx);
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
            .child(timer_section)
            .child(
                div()
                    .w_full()
                    .h(px(TIME_DIVIDER_HEIGHT))
                    .flex_shrink_0()
                    .bg(crate::config::text_color_alpha(0x1f)),
            )
            .child(world_header.flex_shrink_0())
            .child(world_display.flex_shrink_0())
            .when(self.picker_open || picker_progress > 0.001, |el| {
                el.child(picker_section)
            });

        self.popup.wrap_panel("time-widget", current_height, body)
    }
}
