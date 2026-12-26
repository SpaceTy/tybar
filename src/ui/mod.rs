pub mod battery_window;
pub mod power_window;
pub mod device_row;
pub mod hardware_window;
pub mod language_window;
pub mod launcher_window;
pub mod sound_window;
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
pub fn wrap_widget_animation_with_corners(
    base_id: &'static str,
    closing: bool,
    height: f32,
    flush_right: bool,
    body: impl IntoElement,
) -> impl IntoElement {
    use gpui::{prelude::*, px, rgba, svg};

    const CORNER_SIZE: f32 = 36.0;
    let h = height.max(CORNER_SIZE);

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
                let make_static_corner = |_id: &'static str, path: &'static str| {
                    div().relative().top(px(corner_y)).child(
                        svg()
                            .path(path)
                            .size(px(CORNER_SIZE))
                            .text_color(rgba(0x000000ff)),
                    )
                };
                let static_body = div()
                    .flex_1()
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
                    .child(make_static_corner("corner-left", "icons/corner-left.svg"))
                    .child(static_body)
                    .when(!flush_right, |el| {
                        el.child(make_static_corner("corner-right", "icons/corner-right.svg"))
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
                                .text_color(rgba(0x000000ff)),
                        )
                    };
                    let static_body = div().flex_1().h_full().relative().top(relative(0.0)).child(body);
                    return div()
                        .size_full()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_start()
                        .child(make_static_corner("icons/corner-left.svg"))
                        .child(static_body)
                        .when(!flush_right, |el| {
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
                            .text_color(rgba(0x000000ff)),
                    )
                };
                let static_body = div().flex_1().h_full().relative().top(relative(0.0)).child(body);
                return div()
                    .size_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .items_start()
                    .child(make_static_corner("icons/corner-left.svg"))
                    .child(static_body)
                    .when(!flush_right, |el| {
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
    let (anim_suffix, animation) = if closing {
        let close_secs = (WIDGET_CLOSE_DURATION.as_secs_f32() * close_start_ratio).max(0.06);
        (
            "close",
            Animation::new(Duration::from_secs_f32(close_secs)).with_easing(close_ease),
        )
    } else if start_ratio > 0.0 {
        let remaining_ms = (WIDGET_OPEN_DURATION.as_secs_f32() * (1.0 - start_ratio)).max(0.08);
        (
            "open",
            Animation::new(Duration::from_secs_f32(remaining_ms)).with_easing(macos_swipe_ease),
        )
    } else {
        (
            "open",
            Animation::new(take_next_open_duration()).with_easing(macos_swipe_ease),
        )
    };

    let make_corner = |id: &'static str, path: &'static str| {
        let anim = animation.clone();
        div().relative().with_animation(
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
        ).child(
            svg()
                .path(path)
                .size(px(CORNER_SIZE))
                .text_color(rgba(0x000000ff)),
        )
    };

    let body_anim = animation.clone();
    let animated_body = div()
        .flex_1()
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
                el.top(relative(-(1.0 - travel_ratio)))
            },
        )
        .child(body);

    let _ = anim_suffix;

    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_row()
        .items_start()
        .child(make_corner("corner-left", "icons/corner-left.svg"))
        .child(animated_body)
        .when(!flush_right, |el| {
            el.child(make_corner("corner-right", "icons/corner-right.svg"))
        })
        .into_any_element()
}
