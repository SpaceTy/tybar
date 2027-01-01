pub mod battery_window;
pub mod cast_preview;
pub mod clipboard_window;
pub mod device_row;
pub mod hardware_window;
pub mod language_window;
pub mod launcher_window;
pub mod popup;
pub mod power_window;
pub mod quickfiles;
pub mod recording_window;
pub mod sound_window;
pub mod theme_window;
pub mod time_window;
pub mod tray_menu;
pub mod updates_window;
pub mod wifi_window;
pub mod window;

pub use popup::{
    anim_debug_enabled, close_ease, get_swipe_drag_y, macos_swipe_ease, set_swipe_drag_y,
    WIDGET_CLOSE_DURATION, WIDGET_OPEN_DURATION,
};
