pub mod control_window;
pub mod device_row;
pub mod hardware_window;
pub mod time_window;
pub mod wifi_window;
pub mod window;

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui::{div, relative, Animation, AnimationExt, Div, IntoElement, ParentElement, Styled};

pub const WIDGET_OPEN_DURATION: Duration = Duration::from_millis(380);
pub const WIDGET_CLOSE_DURATION: Duration = Duration::from_millis(320);

fn next_open_duration_slot() -> &'static Mutex<Option<Duration>> {
    static SLOT: OnceLock<Mutex<Option<Duration>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Set a one-shot open animation duration for the next popup widget opened.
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

    let (anim_suffix, animation) = if closing {
        (
            "close",
            Animation::new(WIDGET_CLOSE_DURATION).with_easing(close_ease),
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
                let travel_ratio = if closing { 1.0 - delta } else { delta };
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
                let travel_ratio = if closing { 1.0 - delta } else { delta };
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
}
