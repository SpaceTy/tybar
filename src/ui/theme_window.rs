use gpui::{
    div, prelude::*, px, rgba, svg, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, Window,
};

use crate::config::{self, hsv_to_rgba, rgba_to_hsv, ColorKey};
use crate::ui::popup::{PopupCorners, PopupLifecycle};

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

const GROUPS: &[(&str, &[ColorKey])] = &[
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

pub fn theme_widget_height() -> f32 {
    // Tallest group has 10 items -> 3 rows per group at 3 items/col?
    // Each group is rendered as a column of rows; tallest column is 10 rows.
    let max_rows = GROUPS.iter().map(|(_, keys)| keys.len()).max().unwrap_or(1);
    let groups_h =
        THEME_GROUP_TITLE_HEIGHT + 4.0 + max_rows as f32 * THEME_ROW_HEIGHT + (max_rows - 1) as f32 * THEME_ROW_GAP;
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
        + 18.0 // selected bar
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

const PRESETS: &[u32] = &[
    0x000000ff, 0x11111bff, 0x1e1e2eff, 0x89b4faff, 0xcba6f7ff, 0xa6e3a1ff, 0xf9e2afff,
    0xfab387ff, 0xf38ba8ff, 0x94e2d5ff, 0x74c7ecff, 0xffffffff,
];

pub const MAX_ROTATE_SPEED: f32 = 720.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HsvChannel {
    Hue,
    Sat,
    Val,
    RotateSpeed,
}

pub struct ThemeWindow {
    pub popup: PopupLifecycle,
    _activation_sub: gpui::Subscription,
    selected: ColorKey,
    hovered: Option<ColorKey>,
    hsv: (f32, f32, f32),
    dragging: Option<HsvChannel>,
    height: f32,
}

impl ThemeWindow {
    pub fn new(corners: PopupCorners, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let selected = ColorKey::Accent;
        let hsv = rgba_to_hsv(config::get_color(selected));
        let activation_sub =
            PopupLifecycle::observe_activation(window, cx, |w: &mut Self| &mut w.popup);
        Self {
            popup: PopupLifecycle::new(window, corners),
            _activation_sub: activation_sub,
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

    fn select_key(&mut self, key: ColorKey, cx: &mut Context<Self>) {
        self.selected = key;
        self.hsv = rgba_to_hsv(config::get_color(key));
        cx.notify();
    }

    fn slider_ratio(&self, x: f32, right_pad: f32) -> f32 {
        let left = if self.popup.corners.show_left() {
            crate::ui::popup::CORNER_FILLET_SIZE
        } else {
            0.0
        } + THEME_PADDING
            + 20.0; // label width
        let width = (THEME_WIDTH - THEME_PADDING * 2.0 - 20.0 - right_pad).max(1.0);
        ((x - left) / width).clamp(0.0, 1.0)
    }

    fn apply_channel(&mut self, channel: HsvChannel, ratio: f32, cx: &mut Context<Self>) {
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
        let new_rgba = hsv_to_rgba(h, s, v);
        config::set_color(self.selected, new_rgba);
        cx.refresh_windows();
    }

    fn apply_preset(&mut self, rgba: u32, cx: &mut Context<Self>) {
        self.hsv = rgba_to_hsv(rgba);
        config::set_color(self.selected, rgba);
        let _ = config::save_colors_to_config();
        cx.refresh_windows();
    }

    fn render_hsv_slider(
        &self,
        channel: HsvChannel,
        label: &'static str,
        ratio: f32,
        stops: Vec<u32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let track_width = THEME_WIDTH - THEME_PADDING * 2.0 - 20.0;
        let thumb_x = (ratio * (track_width - THEME_THUMB_SIZE))
            .clamp(0.0, (track_width - THEME_THUMB_SIZE).max(0.0));
        let seg_count = stops.len();

        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(THEME_SLIDER_HEIGHT))
            .child(
                div()
                    .w(px(20.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(crate::config::text_color_alpha(0x99))
                    .child(label),
            )
            .child(
                div()
                    .id(match channel {
                        HsvChannel::Hue => "theme-hue-slider",
                        HsvChannel::Sat => "theme-sat-slider",
                        HsvChannel::Val => "theme-val-slider",
                        HsvChannel::RotateSpeed => "theme-speed-slider",
                    })
                    .relative()
                    .flex_1()
                    .h(px(THEME_SLIDER_HEIGHT))
                    .rounded_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                            this.popup.ignore_swipe();
                            this.dragging = Some(channel);
                            let r = this.slider_ratio(f32::from(ev.position.x), 0.0);
                            this.apply_channel(channel, r, cx);
                        }),
                    )
                    .children((0..seg_count).map(|i| div().flex_1().h_full().bg(rgba(stops[i]))))
                    .child(
                        div()
                            .absolute()
                            .top(px((THEME_SLIDER_HEIGHT - THEME_THUMB_SIZE) * 0.5))
                            .left(px(thumb_x))
                            .size(px(THEME_THUMB_SIZE))
                            .rounded_full()
                            .bg(config::text_color())
                            .border_2()
                            .border_color(rgba(0x00000099)),
                    ),
            )
    }
}

impl Render for ThemeWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current_rgba = config::get_color(self.selected);
        let (h, s, v) = self.hsv;

        let steps = 96usize;
        let hue_stops: Vec<u32> = (0..steps)
            .map(|i| hsv_to_rgba(i as f32 / (steps - 1) as f32 * 360.0, 1.0, 1.0))
            .collect();
        let sat_stops: Vec<u32> = (0..steps)
            .map(|i| hsv_to_rgba(h, i as f32 / (steps - 1) as f32, v.max(0.2)))
            .collect();
        let val_stops: Vec<u32> = (0..steps)
            .map(|i| hsv_to_rgba(h, s, i as f32 / (steps - 1) as f32))
            .collect();

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(THEME_HEADER_HEIGHT))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        svg()
                            .path("icons/settings.svg")
                            .size(px(16.0))
                            .text_color(config::accent_color()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(config::text_color())
                            .child("Theme Colors"),
                    ),
            )
            .child(
                div()
                    .id("theme-save-btn")
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded_md()
                    .bg(config::accent_color_alpha(0x33))
                    .hover(|st| st.bg(config::accent_color_alpha(0x55)))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(config::text_color())
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev: &MouseDownEvent, _w, _cx| {
                            this.popup.ignore_swipe();
                            let _ = config::save_colors_to_config();
                        }),
                    )
                    .child("Save"),
            );

        let group_columns = GROUPS.iter().map(|(title, keys)| {
            let cells = keys.iter().copied().map(|key| {
                let active = key == self.selected;
                let c = config::get_color(key);
                div()
                    .id(("theme-key", key as usize))
                    .w_full()
                    .h(px(THEME_ROW_HEIGHT))
                    .px(px(8.0))
                    .rounded_md()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .bg(if active {
                        crate::config::text_color_alpha(0x1f)
                    } else {
                        crate::config::text_color_alpha(0x0a)
                    })
                    .border_1()
                    .border_color(if active {
                        config::accent_color_alpha(0xaa)
                    } else {
                        crate::config::text_color_alpha(0x14)
                    })
                    .hover(|st| st.bg(crate::config::text_color_alpha(0x22)))
                    .on_hover(cx.listener(move |this, is_hovered: &bool, _w, cx| {
                        let next = if *is_hovered {
                            Some(key)
                        } else if this.hovered == Some(key) {
                            None
                        } else {
                            this.hovered
                        };
                        if next != this.hovered {
                            this.hovered = next;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.popup.ignore_swipe();
                            this.select_key(key, cx);
                        }),
                    )
                    .child(
                        div()
                            .size(px(12.0))
                            .rounded_full()
                            .bg(rgba(c))
                            .border_1()
                            .border_color(crate::config::text_color_alpha(0x44)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(config::text_color())
                            .child(key.label()),
                    )
            });

            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(THEME_ROW_GAP))
                .child(
                    div()
                        .h(px(THEME_GROUP_TITLE_HEIGHT))
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(crate::config::text_color_alpha(0x77))
                        .child(*title),
                )
                .children(cells)
        });

        let info_key = self.hovered.unwrap_or(self.selected);
        let selected_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .size(px(12.0))
                            .rounded_sm()
                            .bg(rgba(config::get_color(info_key)))
                            .border_1()
                            .border_color(config::text_color_alpha(0x44)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(config::text_color())
                            .child(info_key.label()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(config::text_color_alpha(0x88))
                            .child(format!("— {}", info_key.description())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .when(
                        !matches!(self.selected, ColorKey::Background | ColorKey::Accent)
                            && current_rgba != config::get_color(ColorKey::Accent),
                        |el| {
                            let key = self.selected;
                            el.child(
                                div()
                                    .id("theme-couple-accent-btn")
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded_sm()
                                    .bg(config::accent_color_alpha(0x33))
                                    .hover(|st| st.bg(config::accent_color_alpha(0x55)))
                                    .text_xs()
                                    .text_color(config::text_color())
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                            this.popup.ignore_swipe();
                                            config::couple_to_accent(key);
                                            this.hsv = rgba_to_hsv(config::get_color(key));
                                            let _ = config::save_colors_to_config();
                                            cx.refresh_windows();
                                        }),
                                    )
                                    .child("Link"),
                            )
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0xaa))
                            .child(config::format_hex_rgb(current_rgba)),
                    ),
            );

        let swatch_row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(THEME_SWATCH_ROW_HEIGHT))
            .children(PRESETS.iter().copied().enumerate().map(|(i, preset)| {
                div()
                    .id(("theme-preset", i))
                    .size(px(THEME_SWATCH_SIZE))
                    .rounded_full()
                    .bg(rgba(preset))
                    .border_1()
                    .border_color(crate::config::text_color_alpha(0x44))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.popup.ignore_swipe();
                            this.apply_preset(preset, cx);
                        }),
                    )
            }));

        let speed_row = {
            let speed = config::rotate_accent_hue_speed();
            let ratio = (speed / MAX_ROTATE_SPEED).clamp(0.0, 1.0);
            let track_width = THEME_WIDTH - THEME_PADDING * 2.0 - 20.0 - 44.0;
            let thumb_x = (ratio * (track_width - THEME_THUMB_SIZE))
                .clamp(0.0, (track_width - THEME_THUMB_SIZE).max(0.0));
            let label_text = if speed <= 0.0 {
                "Off".to_string()
            } else {
                format!("{}°/s", speed.round() as u32)
            };
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(px(THEME_TOGGLE_ROW_HEIGHT))
                .child(
                    div()
                        .w(px(20.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(crate::config::text_color_alpha(0x99))
                        .child("↻"),
                )
                .child(
                    div()
                        .id("theme-rotate-speed-slider")
                        .relative()
                        .flex_1()
                        .h(px(THEME_SLIDER_HEIGHT))
                        .rounded_full()
                        .bg(crate::config::text_color_alpha(0x1f))
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                                this.popup.ignore_swipe();
                                this.dragging = Some(HsvChannel::RotateSpeed);
                                let r = this.slider_ratio(f32::from(ev.position.x), 44.0);
                                this.apply_channel(HsvChannel::RotateSpeed, r, cx);
                            }),
                        )
                        .child(
                            div()
                                .h_full()
                                .w(px(thumb_x + THEME_THUMB_SIZE * 0.5))
                                .bg(config::switch_color()),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px((THEME_SLIDER_HEIGHT - THEME_THUMB_SIZE) * 0.5))
                                .left(px(thumb_x))
                                .size(px(THEME_THUMB_SIZE))
                                .rounded_full()
                                .bg(config::text_color())
                                .border_2()
                                .border_color(rgba(0x00000099)),
                        ),
                )
                .child(
                    div()
                        .w(px(44.0))
                        .pl(px(6.0))
                        .text_xs()
                        .text_color(crate::config::text_color_alpha(0xaa))
                        .child(label_text),
                )
        };

        let tray_outline_row = {
            let enabled = config::tray_outline_enabled();
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(THEME_TOGGLE_ROW_HEIGHT))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(crate::config::text_color_alpha(0x99))
                        .child("Tray outline"),
                )
                .child(
                    div()
                        .id("theme-tray-outline-toggle")
                        .relative()
                        .w(px(34.0))
                        .h(px(18.0))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(if enabled {
                            config::switch_color()
                        } else {
                            config::text_color_alpha(0x1f)
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                this.popup.ignore_swipe();
                                config::set_tray_outline_enabled(!config::tray_outline_enabled());
                                let _ = config::save_colors_to_config();
                                cx.refresh_windows();
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(2.0))
                                .left(px(if enabled { 18.0 } else { 2.0 }))
                                .size(px(14.0))
                                .rounded_full()
                                .bg(config::text_color()),
                        ),
                )
        };

        let panel = div()
            .id("theme-panel-body")
            .w_full()
            .h_full()
            .bg(config::background_color())
            .p(px(THEME_PADDING))
            .flex()
            .flex_col()
            .gap(px(THEME_GAP))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if let Some(ch) = this.dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        let right_pad = if ch == HsvChannel::RotateSpeed {
                            44.0
                        } else {
                            0.0
                        };
                        let r = this.slider_ratio(f32::from(ev.position.x), right_pad);
                        this.apply_channel(ch, r, cx);
                    } else {
                        this.dragging = None;
                        let _ = config::save_colors_to_config();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, _cx| {
                    if this.dragging.take().is_some() {
                        let _ = config::save_colors_to_config();
                    }
                }),
            )
            .child(header)
            .child(div().h(px(THEME_DIVIDER_HEIGHT)).bg(crate::config::text_color_alpha(0x1f)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(THEME_GROUP_GAP))
                    .children(group_columns),
            )
            .child(div().h(px(THEME_DIVIDER_HEIGHT)).bg(crate::config::text_color_alpha(0x1f)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(THEME_SLIDER_GAP))
                    .child(selected_bar)
                    .child(self.render_hsv_slider(HsvChannel::Hue, "H", h / 360.0, hue_stops, cx))
                    .child(self.render_hsv_slider(HsvChannel::Sat, "S", s, sat_stops, cx))
                    .child(self.render_hsv_slider(HsvChannel::Val, "V", v, val_stops, cx)),
            )
            .child(swatch_row)
            .child(tray_outline_row)
            .child(speed_row);

        let panel = self.popup.corners.apply_bottom_rounding(panel);
        let panel = PopupLifecycle::attach_swipe_handlers(panel, cx, |w| &mut w.popup);
        self.popup.wrap_panel("theme-panel", self.height, panel)
    }
}
