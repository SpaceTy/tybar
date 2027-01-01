use std::sync::{Mutex, OnceLock};

pub const SWIPE_DRAG_START_PX: f32 = 10.0;
pub const SWIPE_CLOSE_THRESHOLD_PX: f32 = 80.0;

#[derive(Clone, Copy)]
pub(crate) enum SwipeState {
    Idle,
    Dragging(f32),
    Settling { last_y: f32 },
    Settled,
    Closing(f32),
}

pub(crate) fn swipe_state_slot() -> &'static Mutex<SwipeState> {
    static SLOT: OnceLock<Mutex<SwipeState>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(SwipeState::Idle))
}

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

pub fn get_swipe_drag_y() -> Option<f32> {
    swipe_state_slot().lock().ok().and_then(|slot| match *slot {
        SwipeState::Dragging(y) => Some(y),
        _ => None,
    })
}

pub(crate) fn get_swipe_state() -> SwipeState {
    swipe_state_slot()
        .lock()
        .ok()
        .map(|s| *s)
        .unwrap_or(SwipeState::Idle)
}

pub fn clear_swipe_state() {
    if let Ok(mut slot) = swipe_state_slot().lock() {
        *slot = SwipeState::Idle;
    }
}

pub fn update_swipe_close_drag(start_y: f32, current_y: f32, widget_height: f32) -> bool {
    let dy = start_y - current_y;
    if dy >= SWIPE_DRAG_START_PX {
        set_swipe_drag_y(Some((widget_height - dy).clamp(0.0, widget_height)));
        true
    } else {
        false
    }
}

pub fn finish_swipe_close(start_y: f32, end_y: f32) -> bool {
    if start_y - end_y >= SWIPE_CLOSE_THRESHOLD_PX {
        true
    } else {
        set_swipe_drag_y(None);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swipe_close_thresholds_behave_consistently() {
        clear_swipe_state();
        assert!(!update_swipe_close_drag(200.0, 195.0, 300.0));
        assert!(get_swipe_drag_y().is_none());

        assert!(update_swipe_close_drag(200.0, 150.0, 300.0));
        assert_eq!(get_swipe_drag_y(), Some(250.0));

        assert!(!finish_swipe_close(200.0, 150.0));
        assert!(get_swipe_drag_y().is_none());

        assert!(finish_swipe_close(200.0, 200.0 - SWIPE_CLOSE_THRESHOLD_PX));
        clear_swipe_state();
    }
}
