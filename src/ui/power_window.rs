use std::process::Command;

use gpui::prelude::*;
use gpui::{
    div, px, svg, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, Subscription, Window,
};

use crate::brightness::BrightnessService;
use crate::ui::popup::{PopupCorners, PopupLifecycle, SliderCoalescer};

pub const POWER_WIDGET_WIDTH: f32 = 350.0;
const POWER_PADDING: f32 = 8.0;
const POWER_GAP: f32 = 4.0;
const POWER_ROW_HEIGHT: f32 = 66.0;
const DIVIDER_HEIGHT: f32 = 1.0;
const ACTION_ROW_HEIGHT: f32 = 60.0;

pub fn power_widget_height(has_kbd: bool) -> f32 {
    let slider_rows = if has_kbd { 2.0 } else { 1.0 };
    (POWER_PADDING * 2.0
        + slider_rows * POWER_ROW_HEIGHT
        + (slider_rows - 1.0) * POWER_GAP
        + POWER_GAP
        + DIVIDER_HEIGHT
        + POWER_GAP
        + ACTION_ROW_HEIGHT)
        .round()
}

const TRACK_HEIGHT: f32 = 4.0;
const THUMB_SIZE: f32 = 18.0;
const ROW_PADDING_X: f32 = 12.0;
const ICON_WIDTH: f32 = 24.0;
const ROW_GAP: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderKind {
    ScreenBrightness,
    KbdBrightness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerAction {
    Logout,
    Reboot,
    SoftReboot,
    Shutdown,
}

impl PowerAction {
    fn run(self) {
        let result = match self {
            PowerAction::Logout => {
                if let Ok(session_id) = std::env::var("XDG_SESSION_ID") {
                    Command::new("loginctl")
                        .args(["terminate-session", &session_id])
                        .spawn()
                } else if let Ok(user) = std::env::var("USER") {
                    Command::new("loginctl")
                        .args(["terminate-user", &user])
                        .spawn()
                } else {
                    Command::new("loginctl")
                        .args(["terminate-session", "self"])
                        .spawn()
                }
            }
            PowerAction::Reboot => Command::new("systemctl").arg("reboot").spawn(),
            PowerAction::SoftReboot => Command::new("systemctl").arg("soft-reboot").spawn(),
            PowerAction::Shutdown => Command::new("systemctl").arg("poweroff").spawn(),
        };

        if let Err(err) = result {
            eprintln!("Failed to execute power action {self:?}: {err}");
        }
    }
}

pub struct PowerWidget {
    screen_brightness: f64,
    kbd_brightness: f64,
    has_kbd_brightness: bool,
    screen_slider: SliderCoalescer,
    kbd_slider: SliderCoalescer,
    dragging_slider: Option<SliderKind>,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PowerWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        corners: PopupCorners,
        has_kbd_brightness: bool,
    ) -> Self {
        let initial_screen = BrightnessService::get_screen_brightness().unwrap_or(0.0);
        let initial_kbd = if has_kbd_brightness {
            BrightnessService::get_kbd_brightness().unwrap_or(0.0)
        } else {
            0.0
        };
        let mut this = Self {
            screen_brightness: initial_screen,
            kbd_brightness: initial_kbd,
            has_kbd_brightness,
            screen_slider: SliderCoalescer::new(),
            kbd_slider: SliderCoalescer::new(),
            dragging_slider: None,
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    fn slider_x_bounds() -> (f32, f32) {
        const LEFT_CORNER_WIDTH: f32 = 36.0;
        let left = LEFT_CORNER_WIDTH + POWER_PADDING + ROW_PADDING_X + ICON_WIDTH + ROW_GAP;
        let right = LEFT_CORNER_WIDTH + POWER_WIDGET_WIDTH - POWER_PADDING - ROW_PADDING_X;
        (left, right.max(left + 1.0))
    }

    fn value_from_x(x: f32) -> f64 {
        let (left, right) = Self::slider_x_bounds();
        let ratio = ((x - left) / (right - left)).clamp(0.0, 1.0);
        (ratio as f64) * 100.0
    }

    fn set_slider_value(&mut self, kind: SliderKind, value: f64, cx: &mut Context<Self>) {
        let clamped = value.clamp(0.0, 100.0);
        let pct_int = clamped.round() as i32;
        let prev_int = match kind {
            SliderKind::ScreenBrightness => {
                let prev = self.screen_brightness.round() as i32;
                self.screen_brightness = clamped;
                prev
            }
            SliderKind::KbdBrightness => {
                let prev = self.kbd_brightness.round() as i32;
                self.kbd_brightness = clamped;
                prev
            }
        };
        cx.notify();

        if pct_int == prev_int {
            return;
        }

        let slider = match kind {
            SliderKind::ScreenBrightness => &self.screen_slider,
            SliderKind::KbdBrightness => &self.kbd_slider,
        };
        slider.schedule(pct_int, cx, move |target| {
            let res = match kind {
                SliderKind::ScreenBrightness => {
                    BrightnessService::set_screen_brightness(target as f64)
                }
                SliderKind::KbdBrightness => BrightnessService::set_kbd_brightness(target as f64),
            };
            if let Err(err) = res {
                eprintln!("Failed to set {kind:?}: {err:#}");
            }
        });
    }

    fn render_slider_row(
        &self,
        id: &'static str,
        kind: SliderKind,
        icon_path: &'static str,
        title: &'static str,
        value: f64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pct = value.clamp(0.0, 100.0);
        let fill_color = crate::config::slider_color();
        let (track_left, track_right) = Self::slider_x_bounds();
        let track_width = (track_right - track_left).max(1.0);
        let thumb_offset = ((pct / 100.0) as f32 * (track_width - THUMB_SIZE)).max(0.0);

        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PADDING_X))
            .h(px(POWER_ROW_HEIGHT))
            .child(
                div()
                    .w(px(ICON_WIDTH))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg()
                            .path(icon_path)
                            .size(px(20.))
                            .text_color(crate::config::text_color()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color())
                            .child(title),
                    )
                    .child(
                        div()
                            .id((id, 1usize))
                            .relative()
                            .w_full()
                            .h(px(THUMB_SIZE + 4.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                                    this.dragging_slider = Some(kind);
                                    this.popup.ignore_swipe();
                                    let val = Self::value_from_x(event.position.x.as_f32());
                                    this.set_slider_value(kind, val, cx);
                                }),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(TRACK_HEIGHT))
                                    .rounded_full()
                                    .bg(crate::config::text_color_alpha(0x33))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative((pct / 100.0) as f32))
                                            .rounded_full()
                                            .bg(fill_color),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(thumb_offset))
                                    .top(px(2.))
                                    .size(px(THUMB_SIZE))
                                    .rounded_full()
                                    .bg(crate::config::text_color())
                                    .border_1()
                                    .border_color(crate::config::text_color_alpha(0x40)),
                            ),
                    ),
            )
    }

    fn render_power_button(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &'static str,
        action: PowerAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded_xl()
            .cursor_pointer()
            .bg(crate::config::text_color_alpha(0x12))
            .hover(|style| style.bg(crate::config::text_color_alpha(0x24)))
            .active(|style| style.bg(crate::config::text_color_alpha(0x33)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, _window, _cx| {
                    this.popup.ignore_swipe();
                }),
            )
            .on_click(cx.listener(move |this, _event: &ClickEvent, window, cx| {
                this.start_close(window, cx);
                action.run();
            }))
            .child(
                svg()
                    .path(icon_path)
                    .size(px(18.))
                    .text_color(crate::config::text_color()),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(crate::config::text_color_alpha(0xd9))
                    .child(label),
            )
    }

    fn render_power_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .h(px(ACTION_ROW_HEIGHT))
            .px(px(4.))
            .child(self.render_power_button(
                "power-logout",
                "icons/logout.svg",
                "Logout",
                PowerAction::Logout,
                cx,
            ))
            .child(self.render_power_button(
                "power-reboot",
                "icons/reboot.svg",
                "Reboot",
                PowerAction::Reboot,
                cx,
            ))
            .child(self.render_power_button(
                "power-soft-reboot",
                "icons/refresh.svg",
                "Soft Reboot",
                PowerAction::SoftReboot,
                cx,
            ))
            .child(self.render_power_button(
                "power-shutdown",
                "icons/power.svg",
                "Shutdown",
                PowerAction::Shutdown,
                cx,
            ))
    }

    fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging_slider = None;
        self.popup.on_pointer_up(y, window, cx);
    }
}

impl Render for PowerWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self
            .popup
            .corners
            .apply_bottom_rounding(
                div()
                    .id("power-root")
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(POWER_GAP))
                    .p(px(POWER_PADDING)),
            )
            .bg(crate::config::theme_color())
            .text_color(crate::config::text_color())
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.popup.on_pointer_down(event.position.y.as_f32());
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some(kind) = this.dragging_slider {
                    let val = Self::value_from_x(event.position.x.as_f32());
                    this.set_slider_value(kind, val, cx);
                    return;
                }
                let h = window.viewport_size().height.as_f32();
                this.popup.on_pointer_move(event, h, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .child(self.render_slider_row(
                "screen-brightness",
                SliderKind::ScreenBrightness,
                "icons/display-brightness.svg",
                "Screen Brightness",
                self.screen_brightness,
                cx,
            ))
            .when(self.has_kbd_brightness, |el| {
                el.child(self.render_slider_row(
                    "kbd-brightness",
                    SliderKind::KbdBrightness,
                    "icons/input-keyboard.svg",
                    "Keyboard Brightness",
                    self.kbd_brightness,
                    cx,
                ))
            })
            .child(div().w_full().h(px(DIVIDER_HEIGHT)).bg(crate::config::text_color_alpha(0x22)))
            .child(self.render_power_actions(cx));

        self.popup.wrap_panel(
            "power-widget",
            power_widget_height(self.has_kbd_brightness),
            body,
        )
    }
}
