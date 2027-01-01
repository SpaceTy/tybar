mod controls;
mod render;

use gpui::{Context, Subscription, Window};

use crate::config::{self, hsv_to_rgba, rgba_to_hsv, ColorKey};
use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, CORNER_FILLET_SIZE};

pub const THEME_WIDTH: f32 = 560.0;
pub const THEME_PADDING: f32 = 14.0;
pub const THEME_HEADER_HEIGHT: f32 = 28.0;
pub const THEME_GAP: f32 = 10.0;
pub const THEME_DIVIDER_HEIGHT: f32 = 1.0;
pub const THEME_GROUP_TITLE_HEIGHT: f32 = 14.0;
pub const THEME_ROW_HEIGHT: f32 = 24.0;
pub const THEME_ROW_GAP: f32 = 4.0;
pub const THEME_GROUP_GAP: f32 = 8.0;
pub const THEME_SLIDER_HEIGHT: f32 = 16.0;
pub const THEME_SLIDER_GAP: f32 = 8.0;
pub const THEME_THUMB_SIZE: f32 = 14.0;
pub const THEME_SWATCH_SIZE: f32 = 18.0;
pub const THEME_SWATCH_ROW_HEIGHT: f32 = 22.0;
pub const THEME_TOGGLE_ROW_HEIGHT: f32 = 22.0;
pub const MAX_ROTATE_SPEED: f32 = 720.0;

pub(super) const GROUPS: &[(&str, &[ColorKey])] = &[
    (
        "BASE",
        &[
            ColorKey::Background,
            ColorKey::Accent,
            ColorKey::SecondaryAccent,
            ColorKey::Text,
            ColorKey::Highlight,
            ColorKey::Switch,
            ColorKey::Slider,
            ColorKey::Success,
            ColorKey::Danger,
        ],
    ),
    (
        "TOPBAR",
        &[
            ColorKey::ArchLogo,
            ColorKey::WorkspaceText,
            ColorKey::WifiText,
            ColorKey::WifiIcon,
            ColorKey::TimeText,
            ColorKey::Clock,
            ColorKey::PowerButton,
        ],
    ),
    (
        "MODULES",
        &[
            ColorKey::Audio,
            ColorKey::Bluetooth,
            ColorKey::Updates,
            ColorKey::Quickfiles,
            ColorKey::Battery,
            ColorKey::Hardware,
            ColorKey::Cpu,
            ColorKey::Memory,
            ColorKey::Disk,
            ColorKey::Power,
        ],
    ),
];

pub(super) const PRESETS: &[u32] = &[
    0x000000ff, 0x11111bff, 0x1e1e2eff, 0x89b4faff, 0xcba6f7ff, 0xa6e3a1ff, 0xf9e2afff,
    0xfab387ff, 0xf38ba8ff, 0x94e2d5ff, 0x74c7ecff, 0xffffffff,
];

pub fn theme_widget_height() -> f32 {
    let max_rows = GROUPS.iter().map(|(_, keys)| keys.len()).max().unwrap_or(1);
    let groups_h = THEME_GROUP_TITLE_HEIGHT
        + 4.0
        + max_rows as f32 * THEME_ROW_HEIGHT
        + (max_rows - 1) as f32 * THEME_ROW_GAP;
    let sliders_h = 3.0 * THEME_SLIDER_HEIGHT + 2.0 * THEME_SLIDER_GAP;
    (THEME_PADDING * 2.0
        + THEME_HEADER_HEIGHT
        + THEME_GAP
        + THEME_DIVIDER_HEIGHT
        + THEME_GAP
        + groups_h
        + THEME_GAP
        + THEME_DIVIDER_HEIGHT
        + THEME_GAP
        + 18.0
        + THEME_SLIDER_GAP
        + sliders_h
        + THEME_GAP
        + THEME_SWATCH_ROW_HEIGHT
        + THEME_GAP
        + THEME_TOGGLE_ROW_HEIGHT
        + THEME_GAP
        + THEME_TOGGLE_ROW_HEIGHT)
        .round()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HsvChannel {
    Hue,
    Sat,
    Val,
    RotateSpeed,
}

pub struct ThemeWindow {
    pub popup: PopupLifecycle,
    _activation_sub: Subscription,
    pub(super) selected: ColorKey,
    pub(super) hovered: Option<ColorKey>,
    pub(super) hsv: (f32, f32, f32),
    pub(super) dragging: Option<HsvChannel>,
    pub(super) height: f32,
}

impl PopupWidget for ThemeWindow {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl ThemeWindow {
    pub fn new(corners: PopupCorners, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let selected = ColorKey::Accent;
        let hsv = rgba_to_hsv(config::get_color(selected));
        Self {
            popup: PopupLifecycle::new(window, corners),
            _activation_sub: PopupLifecycle::observe::<Self>(window, cx),
            selected,
            hovered: None,
            hsv,
            dragging: None,
            height: theme_widget_height(),
        }
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub(super) fn select_key(&mut self, key: ColorKey, cx: &mut Context<Self>) {
        self.selected = key;
        self.hsv = rgba_to_hsv(config::get_color(key));
        cx.notify();
    }

    pub(super) fn slider_ratio(&self, x: f32, right_pad: f32) -> f32 {
        let left = if self.popup.corners.show_left() {
            CORNER_FILLET_SIZE
        } else {
            0.0
        } + THEME_PADDING
            + 20.0;
        let width = (THEME_WIDTH - THEME_PADDING * 2.0 - 20.0 - right_pad).max(1.0);
        ((x - left) / width).clamp(0.0, 1.0)
    }

    pub(super) fn apply_channel(&mut self, channel: HsvChannel, ratio: f32, cx: &mut Context<Self>) {
        if channel == HsvChannel::RotateSpeed {
            config::set_rotate_accent_hue_speed(ratio * MAX_ROTATE_SPEED);
            cx.refresh_windows();
            return;
        }
        let (mut h, mut s, mut v) = self.hsv;
        match channel {
            HsvChannel::Hue => h = ratio * 360.0,
            HsvChannel::Sat => s = ratio,
            HsvChannel::Val => v = ratio,
            HsvChannel::RotateSpeed => unreachable!(),
        }
        self.hsv = (h, s, v);
        config::set_color(self.selected, hsv_to_rgba(h, s, v));
        cx.refresh_windows();
    }

    pub(super) fn apply_preset(&mut self, rgba: u32, cx: &mut Context<Self>) {
        self.hsv = rgba_to_hsv(rgba);
        config::set_color(self.selected, rgba);
        let _ = config::save_colors_to_config();
        cx.refresh_windows();
    }
}
