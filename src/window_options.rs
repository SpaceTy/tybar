use std::sync::Arc;

use gpui::layer_shell::Layer;
use gpui::{App, WindowOptions, WindowTextSystem};

use crate::config::Config;
use crate::ui::popup::{
    build_popup_window_options, default_right_margin, display_max_height, PopupCorners,
    PopupHorizontal, PopupWindowSpec,
};
pub use crate::ui::wifi_window::{wifi_widget_height, wifi_widget_width};
pub use crate::ui::window::{bluetooth_widget_height, bluetooth_widget_width};

pub fn build_bluetooth_window_options(
    config: &Config,
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
    device_count: usize,
    content_width: f32,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec::right(
            "bluetooth-widget",
            "com.bluewidget",
            content_width,
            bluetooth_widget_height(device_count, config.window_height as f32),
            corners,
            default_right_margin(cx, right_margin_override),
        )
        .resizable(true),
    )
}

pub fn launcher_max_height(cx: &App) -> f32 {
    display_max_height(cx, 64.0, 200.0, 520.0)
}

pub fn build_launcher_window_options(
    cx: &App,
    apps: &[Arc<crate::launcher::AppEntry>],
) -> (WindowOptions, f32) {
    let text_system = WindowTextSystem::new(cx.text_system().clone());
    let content_width =
        crate::ui::launcher_window::launcher_widget_width_with_system(apps, "", 0, &text_system);
    let height =
        crate::ui::launcher_window::launcher_widget_height(apps.len(), launcher_max_height(cx));
    let options = build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "launcher-widget",
            app_id: "com.launcherwidget",
            content_width,
            height,
            corners: PopupCorners::Both,
            horizontal: PopupHorizontal::Center,
            layer: Layer::Top,
            is_resizable: true,
        },
    );
    (options, height)
}

pub fn build_language_window_options(
    cx: &App,
    left_margin: f32,
    corners: PopupCorners,
    layout_count: usize,
) -> (WindowOptions, f32) {
    let max_height = display_max_height(cx, 48.0, 160.0, 500.0);
    let height = crate::ui::language_window::language_widget_height(layout_count, max_height);
    let options = build_popup_window_options(
        cx,
        PopupWindowSpec::left(
            "language-widget",
            "com.languagewidget",
            crate::ui::language_window::language_widget_width(layout_count),
            height,
            corners,
            left_margin.max(0.0),
        ),
    );
    (options, height)
}

pub fn build_battery_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "battery-widget",
        "com.batterywidget",
        crate::ui::battery_window::BATTERY_WIDGET_WIDTH,
        crate::ui::battery_window::BATTERY_WIDGET_HEIGHT,
        right_margin_override,
        corners,
    )
}

pub fn build_theme_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "theme-widget",
        "com.themewidget",
        crate::ui::theme_window::THEME_WIDTH,
        crate::ui::theme_window::theme_widget_height(),
        right_margin_override,
        corners,
    )
}

pub fn build_hardware_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "hardware-widget",
        "com.hardwarewidget",
        crate::ui::hardware_window::HARDWARE_WIDGET_WIDTH
            + crate::ui::hardware_window::CPU_GRAPH_EXTRA_WIDTH,
        crate::ui::hardware_window::HARDWARE_WIDGET_HEIGHT,
        right_margin_override,
        corners,
    )
}

pub fn build_time_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "time-widget",
        "com.timewidget",
        crate::ui::time_window::TIME_WIDGET_WIDTH,
        crate::ui::time_window::time_widget_height(false, 0),
        right_margin_override,
        corners,
    )
}

pub fn build_updates_window_options(
    cx: &App,
    item_count: usize,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "updates-widget",
        "com.updateswidget",
        crate::ui::updates_window::UPDATES_WIDGET_WIDTH,
        crate::ui::updates_window::updates_widget_height(item_count),
        right_margin_override,
        corners,
    )
}

pub fn build_power_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
    has_kbd: bool,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "power-widget",
        "com.powerwidget",
        crate::ui::power_window::POWER_WIDGET_WIDTH,
        crate::ui::power_window::power_widget_height(has_kbd),
        right_margin_override,
        corners,
    )
}

pub fn build_sound_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
    sink_count: usize,
    source_count: usize,
) -> WindowOptions {
    build_right_fixed(
        cx,
        "sound-widget",
        "com.soundwidget",
        crate::ui::sound_window::SOUND_WIDGET_WIDTH,
        crate::ui::sound_window::sound_widget_height(sink_count, source_count),
        right_margin_override,
        corners,
    )
}

fn build_right_fixed(
    cx: &App,
    namespace: &str,
    app_id: &str,
    content_width: f32,
    height: f32,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec::right(
            namespace,
            app_id,
            content_width,
            height,
            corners,
            default_right_margin(cx, right_margin_override),
        ),
    )
}

pub fn build_wifi_window_options(
    config: &Config,
    cx: &App,
    left_margin: f32,
    corners: PopupCorners,
    network_count: usize,
    content_width: f32,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec::left(
            "wifi-widget",
            "com.wifiwidget",
            content_width + crate::ui::wifi_window::AP_RESERVE,
            wifi_widget_height(network_count, config.window_height as f32),
            corners,
            left_margin.max(0.0),
        )
        .resizable(true),
    )
}
