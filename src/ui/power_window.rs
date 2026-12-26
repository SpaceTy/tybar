use std::process::Command;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, px, rgb, rgba, svg, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, Subscription, Window,
};

use crate::brightness::BrightnessService;
use crate::ui::{wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION};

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
    dragging_slider: Option<SliderKind>,
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    swipe_ignore: bool,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

impl PowerWidget {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, flush_right: bool) -> Self {
        let has_kbd_brightness = BrightnessService::get_kbd_brightness().is_ok();
        let mut this = Self {
            screen_brightness: 0.0,
            kbd_brightness: 0.0,
            has_kbd_brightness,
            dragging_slider: None,
            mouse_down: false,
            swipe_start: None,
            swipe_ignore: false,
            was_active: window.is_window_active(),
            close_started: None,
            flush_right,
            _subscriptions: Vec::new(),
        };

        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
                return;
            }

            if !this.was_active {
                return;
            }

            if !this.mouse_down {
                this.start_close(window, cx);
                return;
            }

            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..10 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;

                    let should_stop = match this.update_in(cx, |this, window, cx| {
                        if window.is_window_active() {
                            return true;
                        }
                        if !this.mouse_down {
                            this.start_close(window, cx);
                            return true;
                        }
                        false
                    }) {
                        Ok(should_stop) => should_stop,
                        Err(_) => true,
                    };

                    if should_stop {
                        break;
                    }
                }
            })
            .detach();
        });
        this._subscriptions.push(activation_subscription);

        // Defer reading values until after the first frame is presented.
        cx.spawn(async move |this, cx| {
            let (screen, kbd) = cx
                .background_executor()
                .spawn(async move {
                    let screen = BrightnessService::get_screen_brightness().ok();
                    let kbd = BrightnessService::get_kbd_brightness().ok();
                    (screen, kbd)
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if let Some(v) = screen {
                    this.screen_brightness = v;
                }
                if let Some(v) = kbd {
                    this.kbd_brightness = v;
                }
                cx.notify();
            });
        })
        .detach();

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_started.is_some() {
            return;
        }
        self.close_started = Some(Instant::now());
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(WIDGET_CLOSE_DURATION)
                .await;
            let _ = this.update_in(cx, |_this, window, _cx| {
                window.remove_window();
            });
        })
        .detach();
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
        match kind {
            SliderKind::ScreenBrightness => self.screen_brightness = clamped,
            SliderKind::KbdBrightness => self.kbd_brightness = clamped,
        }
        cx.notify();

        cx.background_executor()
            .spawn(async move {
                let res = match kind {
                    SliderKind::ScreenBrightness => BrightnessService::set_screen_brightness(clamped),
                    SliderKind::KbdBrightness => BrightnessService::set_kbd_brightness(clamped),
                };
                if let Err(err) = res {
                    eprintln!("Failed to set {kind:?}: {err:#}");
                }
            })
            .detach();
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
        let fill_color = rgb(0x3584e4);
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
                            .text_color(rgb(0xffffff)),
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
                            .text_color(rgb(0xffffff))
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
                                    this.swipe_ignore = true;
                                    let val = Self::value_from_x(event.position.x.as_f32());
                                    this.set_slider_value(kind, val, cx);
                                }),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(TRACK_HEIGHT))
                                    .rounded_full()
                                    .bg(rgba(0xffffff33))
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
                                    .bg(rgb(0x8a8a8e))
                                    .border_1()
                                    .border_color(rgba(0xffffff40)),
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
            .bg(rgba(0xffffff12))
            .hover(|style| style.bg(rgba(0xffffff24)))
            .active(|style| style.bg(rgba(0xffffff33)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, _window, _cx| {
                    this.swipe_ignore = true;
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
                    .text_color(rgb(0xffffff)),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0xffffffd9))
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
        self.mouse_down = false;
        self.dragging_slider = None;

        let Some((start_y, _started_at)) = self.swipe_start.take() else {
            return;
        };
        let ignored = self.swipe_ignore;
        self.swipe_ignore = false;

        if ignored {
            return;
        }

        if crate::ui::finish_swipe_close(start_y, y) {
            self.start_close(window, cx);
        } else {
            cx.notify();
        }
    }
}

impl Render for PowerWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .id("power-root")
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(POWER_GAP))
            .p(px(POWER_PADDING))
            .when(self.flush_right, |el| el.rounded_bl(px(12.)))
            .when(!self.flush_right, |el| el.rounded_b(px(12.)))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.mouse_down = true;
                    let y = event.position.y.as_f32();
                    this.swipe_start = Some((y, Instant::now()));
                    this.swipe_ignore = false;
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some(kind) = this.dragging_slider {
                    let val = Self::value_from_x(event.position.x.as_f32());
                    this.set_slider_value(kind, val, cx);
                    return;
                }
                if !this.mouse_down || event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let Some((start_y, _)) = this.swipe_start else {
                    return;
                };
                if !this.swipe_ignore {
                    let h = window.viewport_size().height.as_f32();
                    if crate::ui::update_swipe_close_drag(start_y, event.position.y.as_f32(), h) {
                        cx.notify();
                    }
                }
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
            .child(div().w_full().h(px(DIVIDER_HEIGHT)).bg(rgba(0xffffff22)))
            .child(self.render_power_actions(cx));

        wrap_widget_animation_with_corners(
            "power-widget",
            self.close_started.is_some(),
            power_widget_height(self.has_kbd_brightness),
            self.flush_right,
            body,
        )
    }
}
