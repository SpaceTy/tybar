use std::f32::consts::PI;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, rgb, rgba, size, Bounds, Context, FocusHandle, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels,
    Render, Subscription, Window,
};

use crate::ui::{close_ease, macos_swipe_ease, wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION};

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

#[derive(Debug, Clone)]
pub struct WorldClockReading {
    pub time: String,
    pub meta: String,
}

pub fn read_world_clock(tz: &str) -> WorldClockReading {
    let output = Command::new("date")
        .env("TZ", tz)
        .arg("+%H:%M\t%a %d · %Z")
        .output();
    if let Ok(out) = output {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let trimmed = text.trim();
            if let Some((time, meta)) = trimmed.split_once('\t') {
                return WorldClockReading {
                    time: time.to_string(),
                    meta: meta.to_string(),
                };
            }
        }
    }
    WorldClockReading {
        time: "--:--".to_string(),
        meta: tz.to_string(),
    }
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
    picker_progress: f32,
    picker_anim_gen: u64,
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
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    was_active: bool,
    close_on_unfocus: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TimeWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        timer: Arc<Mutex<TimerState>>,
        world_tz: Arc<Mutex<String>>,
        flush_right: bool,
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
            picker_progress: 0.0,
            picker_anim_gen: 0,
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
            mouse_down: false,
            swipe_start: None,
            was_active: window.is_window_active(),
            close_on_unfocus,
            close_started: None,
            flush_right,
            focus_handle,
            _subscriptions: Vec::new(),
        };

        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
                return;
            }
            if !this.was_active || !this.close_on_unfocus {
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

        // Live 1s refresh for timer display and world clock
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(1))
                .await;
            let tz_opt = this
                .update(cx, |this, _cx| {
                    this.world_tz.lock().ok().map(|s| s.clone())
                })
                .ok()
                .flatten();
            let Some(tz) = tz_opt else {
                break;
            };
            let reading = cx
                .background_executor()
                .spawn(async move { read_world_clock(&tz) })
                .await;
            if this
                .update(cx, |this, cx| {
                    this.world_reading = reading;
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        })
        .detach();

        this
    }

    pub fn set_close_on_unfocus(&mut self, value: bool) {
        self.close_on_unfocus = value;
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

    fn current_height(&self) -> f32 {
        let rows = filtered_regions(&self.search_query).len();
        let base = time_widget_height(false, 0);
        if self.picker_progress <= 0.0 {
            return base;
        }
        let expanded = time_widget_height(true, rows);
        (base + (expanded - base) * self.picker_progress).round()
    }

    fn resize_to_content(&self, window: &mut Window) {
        let fillet_extra = if self.flush_right { 36.0 } else { 72.0 };
        window.resize(size(
            px(TIME_WIDGET_WIDTH + fillet_extra),
            px(self.current_height()),
        ));
    }

    fn animate_picker_to(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = if open { 1.0 } else { 0.0 };
        let start = self.picker_progress;
        self.picker_anim_gen = self.picker_anim_gen.wrapping_add(1);
        let gen = self.picker_anim_gen;
        if (target - start).abs() < 0.001 {
            self.picker_progress = target;
            self.resize_to_content(window);
            cx.notify();
            return;
        }
        let duration = if open {
            PICKER_OPEN_DURATION
        } else {
            PICKER_CLOSE_DURATION
        };
        let started = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let done = match this.update_in(cx, |this, window, cx| {
                    if this.picker_anim_gen != gen {
                        return true;
                    }
                    let t = (started.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
                    let eased = if open {
                        macos_swipe_ease(t)
                    } else {
                        close_ease(t)
                    };
                    this.picker_progress = start + (target - start) * eased;
                    this.resize_to_content(window);
                    cx.notify();
                    if t >= 1.0 {
                        this.picker_progress = target;
                        this.resize_to_content(window);
                        cx.notify();
                        true
                    } else {
                        false
                    }
                }) {
                    Ok(done) => done,
                    Err(_) => true,
                };
                if done {
                    break;
                }
            }
        })
        .detach();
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

        let mut cfg = crate::config::Config::load();
        cfg.world_clock_tz = tz.to_string();
        let _ = cfg.save();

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
        self.mouse_down = false;
        let was_dial_dragging = self.dial_dragging;
        self.dial_dragging = false;
        let Some((start_y, _started_at)) = self.swipe_start.take() else {
            return;
        };
        if was_dial_dragging {
            crate::ui::set_swipe_drag_y(None);
            return;
        }
        if crate::ui::finish_swipe_close(start_y, y) {
            self.start_close(window, cx);
        } else {
            cx.notify();
        }
    }
}

impl Render for TimeWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            rgb(0xf38ba8)
        } else if timer_snapshot.running {
            rgb(0xa6e3a1)
        } else {
            rgb(0xffffff)
        };

        let remaining = timer_snapshot.remaining_secs as f32;
        let full_rotations = (remaining / SECS_PER_ROTATION).floor() as u32;
        let partial_ratio = (remaining % SECS_PER_ROTATION) / SECS_PER_ROTATION;
        let knob_angle = -PI / 2.0 + 2.0 * PI * partial_ratio;
        let dial_accent = if timer_snapshot.finished {
            rgb(0xf38ba8)
        } else if timer_snapshot.running {
            rgb(0xa6e3a1)
        } else {
            rgb(0x89b4fa)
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
                    this.mouse_down = true;
                    this.swipe_start = None;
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
                        draw_arc(center, radius, -PI / 2.0, 2.0 * PI, 7.0, rgba(0xffffff1a), window);

                        // Minute tick marks (15 ticks per rotation)
                        for i in 0..15 {
                            let angle = -PI / 2.0 + (i as f32 / 15.0) * 2.0 * PI;
                            let is_major = i % 5 == 0;
                            let inner = radius - if is_major { 11.0 } else { 8.0 };
                            let outer = radius - 5.5;
                            let mut builder = PathBuilder::stroke(px(if is_major { 1.5 } else { 1.0 }));
                            builder.move_to(point(
                                center.x + px(inner * angle.cos()),
                                center.y + px(inner * angle.sin()),
                            ));
                            builder.line_to(point(
                                center.x + px(outer * angle.cos()),
                                center.y + px(outer * angle.sin()),
                            ));
                            if let Ok(path) = builder.build() {
                                window.paint_path(
                                    path,
                                    if is_major {
                                        rgba(0xffffff66)
                                    } else {
                                        rgba(0xffffff28)
                                    },
                                );
                            }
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
                            window.paint_path(path, rgb(0xffffff));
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
                            .text_color(rgba(0xffffff77))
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
                                rgba(0xf9e2af2e)
                            } else {
                                rgba(0xa6e3a12e)
                            })
                            .text_color(if timer_snapshot.running {
                                rgb(0xf9e2af)
                            } else {
                                rgb(0xa6e3a1)
                            })
                            .hover(|s| s.bg(rgba(0xffffff26)))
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
                            .bg(rgba(0xffffff12))
                            .text_color(rgba(0xffffffbb))
                            .hover(|s| s.bg(rgba(0xffffff24)))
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
                    .text_color(rgba(0xffffff99))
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
                    .text_color(rgb(0x89b4fa))
                    .bg(if self.hovered_id == Some("world-change") || self.picker_open {
                        rgba(0x89b4fa22)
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
            .bg(rgba(0xffffff0f))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .hover(|s| s.bg(rgba(0xffffff1a)))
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
                            .text_color(rgb(0xffffff))
                            .child(current_region),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgba(0xffffff88))
                            .child(self.world_reading.meta.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xcba6f7))
                    .child(self.world_reading.time.clone()),
            );

        let matches: Vec<(&'static str, &'static str)> = filtered_regions(&self.search_query)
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
                    rgb(0x89b4fa)
                } else {
                    rgba(0x00000000)
                })
        };

        let picker_rows_height = matches.len().max(1) as f32 * TIME_PICKER_ROW_HEIGHT;
        let picker_full_height = TIME_PICKER_SEARCH_HEIGHT + TIME_GAP + picker_rows_height;
        let picker_section = div()
            .w_full()
            .h(px((picker_full_height * self.picker_progress).max(0.0)))
            .flex_shrink_0()
            .overflow_hidden()
            .opacity(self.picker_progress)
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
                    .bg(rgba(0xffffff14))
                    .border_1()
                    .border_color(if self.search_focused {
                        rgba(0x89b4fa88)
                    } else {
                        rgba(0xffffff14)
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_xs()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _event: &MouseDownEvent, window, cx| {
                            this.mouse_down = true;
                            this.swipe_start = None;
                            this.focus_search(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .when(self.search_query.is_empty(), |el| {
                        el.when(self.search_focused, |el| el.child(make_cursor_bar()))
                            .child(
                                div()
                                    .text_color(rgba(0xffffff66))
                                    .child("Type city or region…"),
                            )
                    })
                    .when(!self.search_query.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(rgb(0xffffff))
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
                                .text_color(rgba(0xffffff66))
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
                                rgba(0x89b4fa26)
                            } else if is_hovered {
                                rgba(0xffffff14)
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
                                        rgb(0x89b4fa)
                                    } else {
                                        rgb(0xffffff)
                                    })
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgba(0xffffff66))
                                    .child(tz),
                            )
                    })),
            );

        let body = div()
            .id("time-widget-root")
            .track_focus(&self.focus_handle)
            .w_full()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_start()
            .gap(px(TIME_GAP))
            .p(px(TIME_PADDING))
            .when(self.flush_right, |el| el.rounded_bl(px(12.)))
            .when(!self.flush_right, |el| el.rounded_b(px(12.)))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    this.mouse_down = true;
                    this.swipe_start = Some((event.position.y.as_f32(), Instant::now()));
                    this.unfocus_search(cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.dial_dragging {
                    this.update_dial_drag(event.position, cx);
                    return;
                }
                if !this.mouse_down || event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let Some((start_y, _)) = this.swipe_start else {
                    return;
                };
                let h = window.viewport_size().height.as_f32();
                if crate::ui::update_swipe_close_drag(start_y, event.position.y.as_f32(), h) {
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
            .child(timer_section)
            .child(
                div()
                    .w_full()
                    .h(px(TIME_DIVIDER_HEIGHT))
                    .flex_shrink_0()
                    .bg(rgba(0xffffff1f)),
            )
            .child(world_header.flex_shrink_0())
            .child(world_display.flex_shrink_0())
            .when(self.picker_open || self.picker_progress > 0.001, |el| el.child(picker_section));

        wrap_widget_animation_with_corners(
            "time-widget",
            self.close_started.is_some(),
            self.current_height(),
            self.flush_right,
            body,
        )
    }
}
