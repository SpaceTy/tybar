pub mod clipboard_window;
pub mod quickfiles;
pub mod recording_window;
pub mod battery_window;
pub mod device_row;
pub mod hardware_window;
pub mod language_window;
pub mod launcher_window;
pub mod popup;
pub mod power_window;
pub mod sound_window;
pub mod theme_window;
pub mod time_window;
pub mod updates_window;
pub mod wifi_window;
pub mod window;

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gpui::{div, relative, Animation, AnimationExt, IntoElement};

pub const WIDGET_OPEN_DURATION: Duration = Duration::from_millis(380);
pub const WIDGET_CLOSE_DURATION: Duration = Duration::from_millis(320);

/// State for a swipe-drag gesture: either actively held at `Some(y)` or
/// settling from `start_ratio` to `1.0` after release.
#[derive(Clone, Copy)]
enum SwipeState {
    Idle,
    Dragging(f32),
    Settling { last_y: f32 },
    Settled,
    Closing(f32),
}

fn swipe_state_slot() -> &'static Mutex<SwipeState> {
    static SLOT: OnceLock<Mutex<SwipeState>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(SwipeState::Idle))
}

/// Set the live vertical finger position (in px from top of screen) while dragging
/// a widget open from the topbar, or `None` when the drag ends.
pub fn set_swipe_drag_y(y: Option<f32>) {
    if let Ok(mut slot) = swipe_state_slot().lock() {
        *slot = match y {
            Some(pos) => SwipeState::Dragging(pos),
            None => match *slot {
                SwipeState::Dragging(last_y) => SwipeState::Settling { last_y },
                other => other,
            },
        };
    }
}

/// Read the live vertical finger position while dragging, if active.
pub fn get_swipe_drag_y() -> Option<f32> {
    swipe_state_slot().lock().ok().and_then(|slot| match *slot {
        SwipeState::Dragging(y) => Some(y),
        _ => None,
    })
}

fn get_swipe_state() -> SwipeState {
    swipe_state_slot()
        .lock()
        .ok()
        .map(|s| *s)
        .unwrap_or(SwipeState::Idle)
}

/// Clear any active or settling swipe state (e.g. when a new normal open/close starts).
pub fn clear_swipe_state() {
    if let Ok(mut slot) = swipe_state_slot().lock() {
        *slot = SwipeState::Idle;
    }
}

/// Shared swipe-up-to-close constants matching the reference Bluetooth widget.
pub const SWIPE_DRAG_START_PX: f32 = 10.0;
pub const SWIPE_CLOSE_THRESHOLD_PX: f32 = 80.0;

/// Update the live drag position for an upward swipe starting inside a widget window.
/// Returns `true` when the gesture has crossed `SWIPE_DRAG_START_PX` and the widget
/// should call `cx.notify()`.
pub fn update_swipe_close_drag(start_y: f32, current_y: f32, widget_height: f32) -> bool {
    let dy = start_y - current_y;
    if dy >= SWIPE_DRAG_START_PX {
        set_swipe_drag_y(Some((widget_height - dy).clamp(0.0, widget_height)));
        true
    } else {
        false
    }
}

/// Decide whether releasing an upward swipe should close the widget (`true`) or
/// settle smoothly back open (`false`).
pub fn finish_swipe_close(start_y: f32, end_y: f32) -> bool {
    if start_y - end_y >= SWIPE_CLOSE_THRESHOLD_PX {
        true
    } else {
        set_swipe_drag_y(None);
        false
    }
}

fn next_open_duration_slot() -> &'static Mutex<Option<Duration>> {
    static SLOT: OnceLock<Mutex<Option<Duration>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Set a one-shot open animation duration for the next popup widget opened.
#[allow(dead_code)]
pub fn set_next_open_duration(duration: Duration) {
    if let Ok(mut slot) = next_open_duration_slot().lock() {
        *slot = Some(duration);
    }
}

fn take_next_open_duration() -> Duration {
    next_open_duration_slot()
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or(WIDGET_OPEN_DURATION)
}

/// Map a downward swipe speed (px/s) to a clamped open animation duration.
#[allow(dead_code)]
pub fn swipe_open_duration(velocity_px_per_sec: f32) -> Duration {
    // Reference widget travel distance ~300px; clamp duration to feel snappy yet smooth.
    let raw_secs = if velocity_px_per_sec > 50.0 {
        300.0 / velocity_px_per_sec
    } else {
        WIDGET_OPEN_DURATION.as_secs_f32()
    };
    Duration::from_secs_f32(raw_secs.clamp(0.11, 0.42))
}

pub fn anim_debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("TYBAR_TEST_ANIM").is_some())
}

pub fn frame_log_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("TYBAR_FRAME_LOG").is_some())
}

struct FrameLogState {
    key: (&'static str, bool),
    start: std::time::Instant,
    last: std::time::Instant,
    frame: u32,
    finished: bool,
}

fn log_animation_frame(base_id: &'static str, closing: bool, delta: f32, travel_ratio: f32) {
    if !frame_log_enabled() {
        return;
    }
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};

    static STATE: OnceLock<Mutex<Option<FrameLogState>>> = OnceLock::new();
    static FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

    let now = std::time::Instant::now();
    let key = (base_id, closing);
    let (frame, elapsed_ms, dt_ms, is_new) = {
        let mut guard = STATE.get_or_init(|| Mutex::new(None)).lock().unwrap();
        // Cursor blinks and other redraws can invoke a completed animation.
        // They are not additional animation frames.
        if delta >= 1.0 && guard.as_ref().is_some_and(|s| s.key == key && s.finished) {
            return;
        }
        let is_new = match guard.as_ref() {
            Some(s) => s.key != key || now.duration_since(s.last).as_millis() > 250 || delta == 0.0 && s.frame > 0,
            None => true,
        };
        if is_new {
            *guard = Some(FrameLogState {
                key,
                start: now,
                last: now,
                frame: 0,
                finished: delta >= 1.0,
            });
            (0u32, 0.0_f64, 0.0_f64, true)
        } else {
            let s = guard.as_mut().unwrap();
            s.frame += 1;
            s.finished = delta >= 1.0;
            let dt = now.duration_since(s.last).as_secs_f64() * 1000.0;
            let elapsed = now.duration_since(s.start).as_secs_f64() * 1000.0;
            s.last = now;
            (s.frame, elapsed, dt, false)
        }
    };

    let mut file_guard = FILE
        .get_or_init(|| {
            let f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/tmp/tybar-frames.log")
                .ok();
            Mutex::new(f)
        })
        .lock()
        .unwrap();

    if let Some(file) = file_guard.as_mut() {
        let phase = if closing { "close" } else { "open" };
        if is_new {
            let _ = writeln!(file, "=== {base_id} {phase} ===");
        }
        let _ = writeln!(
            file,
            "  frame={frame:02} t={elapsed_ms:6.2}ms dt={dt_ms:5.2}ms delta={delta:.3} travel={travel_ratio:.3}"
        );
        let _ = file.flush();
    }
}

/// Critically damped spring curve matching the fast-start, silky-deceleration
/// feel of the macOS workspace swipe gesture (no overshoot, normalized to 0..1).
pub fn macos_swipe_ease(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let omega = 9.0_f32;
    let raw = |x: f32| 1.0 - (1.0 + omega * x) * (-omega * x).exp();
    raw(t) / raw(1.0)
}

/// Smooth cubic ease-in-out for closing so the first frames accelerate gently
/// (hiding any compositor focus-switch hitch) and decelerate softly at the end.
pub fn close_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Wraps a widget body and optional concave corner fillets so the corners move
/// with the leading edge of the widget for the first 36px, then pin flush to
/// the bar while the widget body continues moving independently.
///
/// Takes an explicit [`popup::PopupCorners`] so left-anchored and right-anchored
/// widgets hide the exact right edge fillet.
pub fn wrap_widget_animation_with_popup_corners(
    base_id: &'static str,
    closing: bool,
    height: f32,
    corners: popup::PopupCorners,
    body: impl IntoElement,
) -> impl IntoElement {
    use gpui::{prelude::*, px, svg};

    const CORNER_SIZE: f32 = popup::CORNER_FILLET_SIZE;
    let h = height.max(CORNER_SIZE);
    let show_left = corners.show_left();
    let show_right = corners.show_right();

    // While actively dragging down from the topbar, lock the widget and its concave
    // corner fillets directly to the finger's vertical position (1:1 tracking).
    // After release, settle from the release ratio to 1.0 (or stay static at 1.0
    // if already pulled all the way open) so it never teleports back to 0.
    let mut settle_start_ratio: Option<f32> = None;
    let mut close_start_ratio: f32 = 1.0;
    if closing {
        match get_swipe_state() {
            SwipeState::Dragging(last_y) => {
                let ratio = (last_y / h).clamp(0.0, 1.0);
                close_start_ratio = ratio;
                if let Ok(mut slot) = swipe_state_slot().lock() {
                    *slot = SwipeState::Closing(ratio);
                }
            }
            SwipeState::Closing(ratio) => {
                close_start_ratio = ratio;
            }
            _ => {
                clear_swipe_state();
            }
        }
    } else {
        match get_swipe_state() {
            SwipeState::Dragging(drag_y) => {
                let travel_ratio = (drag_y / h).clamp(0.0, 1.0);
                let corner_y = -(1.0 - travel_ratio) * CORNER_SIZE;
                let make_static_corner = |path: &'static str| {
                    div().relative().top(px(corner_y)).child(
                        svg()
                            .path(path)
                            .size(px(CORNER_SIZE))
                            .text_color(crate::config::theme_color()),
                    )
                };
                let static_body = div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .top(relative(-(1.0 - travel_ratio)))
                    .child(body);

                return div()
                    .size_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .items_start()
                    .when(show_left, |el| {
                        el.child(make_static_corner("icons/corner-left.svg"))
                    })
                    .child(static_body)
                    .when(show_right, |el| {
                        el.child(make_static_corner("icons/corner-right.svg"))
                    })
                    .into_any_element();
            }
            SwipeState::Settling { last_y } => {
                let start_ratio = (last_y / h).clamp(0.0, 1.0);
                if start_ratio >= 0.99 {
                    if let Ok(mut slot) = swipe_state_slot().lock() {
                        *slot = SwipeState::Settled;
                    }
                    let make_static_corner = |path: &'static str| {
                        div().relative().top(px(0.0)).child(
                            svg()
                                .path(path)
                                .size(px(CORNER_SIZE))
                                .text_color(crate::config::theme_color()),
                        )
                    };
                    let static_body = div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .relative()
                        .top(relative(0.0))
                        .child(body);
                    return div()
                        .size_full()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_start()
                        .when(show_left, |el| {
                            el.child(make_static_corner("icons/corner-left.svg"))
                        })
                        .child(static_body)
                        .when(show_right, |el| {
                            el.child(make_static_corner("icons/corner-right.svg"))
                        })
                        .into_any_element();
                }
                settle_start_ratio = Some(start_ratio);
            }
            SwipeState::Settled => {
                let make_static_corner = |path: &'static str| {
                    div().relative().top(px(0.0)).child(
                        svg()
                            .path(path)
                            .size(px(CORNER_SIZE))
                            .text_color(crate::config::theme_color()),
                    )
                };
                let static_body =
                    div().flex_1().h_full().relative().top(relative(0.0)).child(body);
                return div()
                    .size_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .items_start()
                    .when(show_left, |el| {
                        el.child(make_static_corner("icons/corner-left.svg"))
                    })
                    .child(static_body)
                    .when(show_right, |el| {
                        el.child(make_static_corner("icons/corner-right.svg"))
                    })
                    .into_any_element();
            }
            SwipeState::Idle => {}
            SwipeState::Closing(_) => {
                clear_swipe_state();
            }
        }
    }

    let start_ratio = settle_start_ratio.unwrap_or(0.0);
    let animation = if closing {
        let close_secs = (WIDGET_CLOSE_DURATION.as_secs_f32() * close_start_ratio).max(0.06);
        Animation::new(Duration::from_secs_f32(close_secs)).with_easing(close_ease)
    } else if start_ratio > 0.0 {
        let remaining_ms = (WIDGET_OPEN_DURATION.as_secs_f32() * (1.0 - start_ratio)).max(0.08);
        Animation::new(Duration::from_secs_f32(remaining_ms)).with_easing(macos_swipe_ease)
    } else {
        Animation::new(take_next_open_duration()).with_easing(macos_swipe_ease)
    };

    let make_corner = |id: &'static str, path: &'static str| {
        let anim = animation.clone();
        div()
            .relative()
            .with_animation(
                (id, if closing { 1usize } else { 0usize }),
                anim,
                move |el, delta| {
                    let travel_ratio = if closing {
                        close_start_ratio * (1.0 - delta)
                    } else {
                        start_ratio + (1.0 - start_ratio) * delta
                    };
                    let corner_y = -(1.0 - travel_ratio) * CORNER_SIZE;
                    el.top(px(corner_y))
                },
            )
            .child(
                svg()
                    .path(path)
                    .size(px(CORNER_SIZE))
                    .text_color(crate::config::theme_color()),
            )
    };

    let body_anim = animation.clone();
    let animated_body = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .with_animation(
            (base_id, if closing { 3usize } else { 2usize }),
            body_anim,
            move |el, delta| {
                let travel_ratio = if closing {
                    close_start_ratio * (1.0 - delta)
                } else {
                    start_ratio + (1.0 - start_ratio) * delta
                };
                log_animation_frame(base_id, closing, delta, travel_ratio);
                el.top(relative(-(1.0 - travel_ratio)))
            },
        )
        .child(body);

    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_row()
        .items_start()
        .when(show_left, |el| {
            el.child(make_corner("corner-left", "icons/corner-left.svg"))
        })
        .child(animated_body)
        .when(show_right, |el| {
            el.child(make_corner("corner-right", "icons/corner-right.svg"))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_curves_are_normalized_and_monotonic() {
        assert_eq!(close_ease(0.0), 0.0);
        assert_eq!(close_ease(1.0), 1.0);
        assert!((close_ease(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(macos_swipe_ease(0.0), 0.0);
        assert_eq!(macos_swipe_ease(1.0), 1.0);

        let mut prev_c = -1.0_f32;
        let mut prev_m = -1.0_f32;
        for step in 0..=100 {
            let t = step as f32 / 100.0;
            let c = close_ease(t);
            let m = macos_swipe_ease(t);
            assert!(c >= prev_c && c <= 1.0);
            assert!(m >= prev_m && m <= 1.0);
            prev_c = c;
            prev_m = m;
        }
    }

    #[test]
    fn swipe_close_thresholds_behave_consistently() {
        clear_swipe_state();
        assert!(!update_swipe_close_drag(200.0, 195.0, 300.0));
        assert!(get_swipe_drag_y().is_none());

        assert!(update_swipe_close_drag(200.0, 150.0, 300.0));
        assert_eq!(get_swipe_drag_y(), Some(250.0));

        // Release below threshold: does not close, transitions to Settling
        assert!(!finish_swipe_close(200.0, 150.0));
        assert!(get_swipe_drag_y().is_none());

        // Release at/above threshold: closes
        assert!(finish_swipe_close(200.0, 200.0 - SWIPE_CLOSE_THRESHOLD_PX));
        clear_swipe_state();
    }
}
