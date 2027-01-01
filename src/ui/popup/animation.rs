use std::time::Duration;

use gpui::prelude::*;
use gpui::{div, px, relative, svg, Animation, AnimationExt, AnyElement, IntoElement};

use super::frame_log::log_animation_frame;
use super::swipe::{clear_swipe_state, get_swipe_state, swipe_state_slot, SwipeState};
use super::window::{PopupCorners, CORNER_FILLET_SIZE};

pub const WIDGET_OPEN_DURATION: Duration = Duration::from_millis(380);
pub const WIDGET_CLOSE_DURATION: Duration = Duration::from_millis(320);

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
/// and decelerate softly at the end.
pub fn close_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn render_static_frame(
    body: impl IntoElement,
    show_left: bool,
    show_right: bool,
    travel_ratio: f32,
) -> AnyElement {
    let corner_y = -(1.0 - travel_ratio) * CORNER_FILLET_SIZE;
    let make_corner = |path: &'static str| {
        div().relative().top(px(corner_y)).child(
            svg()
                .path(path)
                .size(px(CORNER_FILLET_SIZE))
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

    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_row()
        .items_start()
        .when(show_left, |el| el.child(make_corner("icons/corner-left.svg")))
        .child(static_body)
        .when(show_right, |el| el.child(make_corner("icons/corner-right.svg")))
        .into_any_element()
}

/// Wraps a widget body and optional concave corner fillets with open/close/drag animation.
pub fn wrap_widget_animation_with_popup_corners(
    base_id: &'static str,
    closing: bool,
    height: f32,
    corners: PopupCorners,
    body: impl IntoElement,
) -> AnyElement {
    let h = height.max(CORNER_FILLET_SIZE);
    let show_left = corners.show_left();
    let show_right = corners.show_right();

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
            SwipeState::Closing(ratio) => close_start_ratio = ratio,
            _ => clear_swipe_state(),
        }
    } else {
        match get_swipe_state() {
            SwipeState::Dragging(drag_y) => {
                return render_static_frame(body, show_left, show_right, (drag_y / h).clamp(0.0, 1.0));
            }
            SwipeState::Settling { last_y } => {
                let start_ratio = (last_y / h).clamp(0.0, 1.0);
                if start_ratio >= 0.99 {
                    if let Ok(mut slot) = swipe_state_slot().lock() {
                        *slot = SwipeState::Settled;
                    }
                    return render_static_frame(body, show_left, show_right, 1.0);
                }
                settle_start_ratio = Some(start_ratio);
            }
            SwipeState::Settled => return render_static_frame(body, show_left, show_right, 1.0),
            SwipeState::Idle => {}
            SwipeState::Closing(_) => clear_swipe_state(),
        }
    }

    let start_ratio = settle_start_ratio.unwrap_or(0.0);
    let animation = if closing {
        let secs = (WIDGET_CLOSE_DURATION.as_secs_f32() * close_start_ratio).max(0.06);
        Animation::new(Duration::from_secs_f32(secs)).with_easing(close_ease)
    } else if start_ratio > 0.0 {
        let secs = (WIDGET_OPEN_DURATION.as_secs_f32() * (1.0 - start_ratio)).max(0.08);
        Animation::new(Duration::from_secs_f32(secs)).with_easing(macos_swipe_ease)
    } else {
        Animation::new(WIDGET_OPEN_DURATION).with_easing(macos_swipe_ease)
    };

    let make_corner = |id: &'static str, path: &'static str| {
        div()
            .relative()
            .with_animation(
                (id, usize::from(closing)),
                animation.clone(),
                move |el, delta| {
                    let travel = if closing {
                        close_start_ratio * (1.0 - delta)
                    } else {
                        start_ratio + (1.0 - start_ratio) * delta
                    };
                    el.top(px(-(1.0 - travel) * CORNER_FILLET_SIZE))
                },
            )
            .child(
                svg()
                    .path(path)
                    .size(px(CORNER_FILLET_SIZE))
                    .text_color(crate::config::theme_color()),
            )
    };

    let animated_body = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .with_animation(
            (base_id, if closing { 3usize } else { 2usize }),
            animation.clone(),
            move |el, delta| {
                let travel = if closing {
                    close_start_ratio * (1.0 - delta)
                } else {
                    start_ratio + (1.0 - start_ratio) * delta
                };
                log_animation_frame(base_id, closing, delta, travel);
                el.top(relative(-(1.0 - travel)))
            },
        )
        .child(body);

    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_row()
        .items_start()
        .when(show_left, |el| el.child(make_corner("corner-left", "icons/corner-left.svg")))
        .child(animated_body)
        .when(show_right, |el| el.child(make_corner("corner-right", "icons/corner-right.svg")))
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

        let (mut prev_c, mut prev_m) = (-1.0_f32, -1.0_f32);
        for step in 0..=100 {
            let t = step as f32 / 100.0;
            let (c, m) = (close_ease(t), macos_swipe_ease(t));
            assert!(c >= prev_c && c <= 1.0);
            assert!(m >= prev_m && m <= 1.0);
            prev_c = c;
            prev_m = m;
        }
    }
}
