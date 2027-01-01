pub mod animation;
pub mod animators;
pub mod chrome;
pub mod frame_log;
pub mod lifecycle;
pub mod panel;
pub mod swipe;
pub mod window;

pub use animation::{close_ease, macos_swipe_ease, WIDGET_CLOSE_DURATION, WIDGET_OPEN_DURATION};
pub use animators::{DynamicSize, ProgressAnimator, ResizeAnimator, SliderCoalescer};
pub use chrome::{
    corner_outline, format_elapsed, header_icon_button, horizontal_divider, measure_text_width,
    measure_text_width_with_system, refresh_button, set_input_region_size, slider_track_and_thumb,
    vertical_divider,
};
pub use frame_log::anim_debug_enabled;
pub use lifecycle::{PopupLifecycle, PopupWidget};
pub use swipe::{get_swipe_drag_y, set_swipe_drag_y};
pub use window::{
    build_popup_window_options, default_right_margin, display_max_height, left_aligned_placement,
    right_aligned_placement, PopupCorners, PopupHorizontal, PopupWindowSpec, CORNER_FILLET_SIZE,
};
