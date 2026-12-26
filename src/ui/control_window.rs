use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, linear_color_stop, linear_gradient, px, rgb, rgba, svg, App, ClickEvent, Context,
    FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, Subscription,
    Window,
};

use crate::audio::AudioService;
use crate::brightness::BrightnessService;
use crate::ui::{wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION};

pub const CONTROL_WIDGET_WIDTH: f32 = 350.0;
pub const CONTROL_WIDGET_HEIGHT: f32 = 304.0;

const HEADER_HEIGHT: f32 = 46.0;
const TRACK_HEIGHT: f32 = 4.0;
const THUMB_SIZE: f32 = 18.0;
const PADDING_X: f32 = 8.0;
const ROW_PADDING_X: f32 = 12.0;
const ICON_WIDTH: f32 = 24.0;
const ROW_GAP: f32 = 12.0;
const MUTE_BUTTON_SIZE: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderKind {
    ScreenBrightness,
    KbdBrightness,
    OutputVolume,
    InputVolume,
}

pub struct ControlWidget {
    screen_brightness: f64,
    kbd_brightness: f64,
    output_volume: f64,
    output_muted: bool,
    input_volume: f64,
    input_muted: bool,
    dragging_slider: Option<SliderKind>,
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    swipe_ignore: bool,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

fn icon_button(
    id: &'static str,
    icon_path: &'static str,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(
            svg()
                .path(icon_path)
                .size(px(16.))
                .text_color(rgb(0xffffff)),
        )
}

impl ControlWidget {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, flush_right: bool) -> Self {
        let mut this = Self {
            screen_brightness: 0.0,
            kbd_brightness: 0.0,
            output_volume: 0.0,
            output_muted: false,
            input_volume: 0.0,
            input_muted: false,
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
            let (screen, kbd, out_vol, out_mute, in_vol, in_mute) = cx
                .background_executor()
                .spawn(async move {
                    let screen = BrightnessService::get_screen_brightness().ok();
                    let kbd = BrightnessService::get_kbd_brightness().ok();
                    let out_vol = AudioService::get_sink_volume().ok();
                    let out_mute = AudioService::get_sink_mute().ok();
                    let in_vol = AudioService::get_source_volume().ok();
                    let in_mute = AudioService::get_source_mute().ok();
                    (screen, kbd, out_vol, out_mute, in_vol, in_mute)
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if let Some(v) = screen {
                    this.screen_brightness = v;
                }
                if let Some(v) = kbd {
                    this.kbd_brightness = v;
                }
                if let Some(v) = out_vol {
                    this.output_volume = v;
                }
                if let Some(m) = out_mute {
                    this.output_muted = m;
                }
                if let Some(v) = in_vol {
                    this.input_volume = v;
                }
                if let Some(m) = in_mute {
                    this.input_muted = m;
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

    fn slider_x_bounds(kind: SliderKind) -> (f32, f32) {
        let has_mute = matches!(kind, SliderKind::OutputVolume | SliderKind::InputVolume);
        let left = PADDING_X + ROW_PADDING_X + ICON_WIDTH + ROW_GAP;
        let mute_space = if has_mute {
            MUTE_BUTTON_SIZE + ROW_GAP
        } else {
            0.0
        };
        let right = CONTROL_WIDGET_WIDTH - PADDING_X - ROW_PADDING_X - mute_space;
        (left, right.max(left + 1.0))
    }

    fn value_from_x(kind: SliderKind, x: f32) -> f64 {
        let (left, right) = Self::slider_x_bounds(kind);
        let ratio = ((x - left) / (right - left)).clamp(0.0, 1.0);
        (ratio as f64) * 100.0
    }

    fn set_slider_value(&mut self, kind: SliderKind, value: f64, cx: &mut Context<Self>) {
        let clamped = value.clamp(0.0, 100.0);
        match kind {
            SliderKind::ScreenBrightness => self.screen_brightness = clamped,
            SliderKind::KbdBrightness => self.kbd_brightness = clamped,
            SliderKind::OutputVolume => self.output_volume = clamped,
            SliderKind::InputVolume => self.input_volume = clamped,
        }
        cx.notify();

        cx.background_executor()
            .spawn(async move {
                let res = match kind {
                    SliderKind::ScreenBrightness => BrightnessService::set_screen_brightness(clamped),
                    SliderKind::KbdBrightness => BrightnessService::set_kbd_brightness(clamped),
                    SliderKind::OutputVolume => AudioService::set_sink_volume(clamped),
                    SliderKind::InputVolume => AudioService::set_source_volume(clamped),
                };
                if let Err(err) = res {
                    eprintln!("Failed to set {kind:?}: {err:#}");
                }
            })
            .detach();
    }

    fn toggle_output_mute(&mut self, cx: &mut Context<Self>) {
        let mute = !self.output_muted;
        self.output_muted = mute;
        cx.notify();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = AudioService::set_sink_mute(mute) {
                    eprintln!("Failed to set output mute: {err:#}");
                }
            })
            .detach();
    }

    fn toggle_input_mute(&mut self, cx: &mut Context<Self>) {
        let mute = !self.input_muted;
        self.input_muted = mute;
        cx.notify();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = AudioService::set_source_mute(mute) {
                    eprintln!("Failed to set input mute: {err:#}");
                }
            })
            .detach();
    }

    fn render_header(&mut self) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .py(px(4.))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child("Controls"),
            )
            .child(div().flex_1())
    }

    fn render_slider_row(
        &self,
        id: &'static str,
        kind: SliderKind,
        icon_path: &'static str,
        title: &'static str,
        value: f64,
        mute_state: Option<(&'static str, bool)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pct = value.clamp(0.0, 100.0);
        let is_muted = mute_state.map(|(_, m)| m).unwrap_or(false);
        let fill_color = if is_muted {
            rgba(0xffffff4d)
        } else {
            rgb(0x3584e4)
        };
        let (track_left, track_right) = Self::slider_x_bounds(kind);
        let track_width = (track_right - track_left).max(1.0);
        let thumb_offset = ((pct / 100.0) as f32 * (track_width - THUMB_SIZE)).max(0.0);

        let mut row = div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PADDING_X))
            .py(px(10.))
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
                            .text_color(if is_muted {
                                rgba(0xffffff80)
                            } else {
                                rgb(0xffffff)
                            }),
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
                                    let val = Self::value_from_x(kind, event.position.x.as_f32());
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
            );

        if let Some((mute_icon_path, muted)) = mute_state {
            let btn_id = match kind {
                SliderKind::OutputVolume => "output-mute-btn",
                SliderKind::InputVolume => "input-mute-btn",
                _ => "mute-btn",
            };
            row = row.child(
                div()
                    .id(btn_id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(MUTE_BUTTON_SIZE))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(0xffffff1a)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.swipe_ignore = true;
                            match kind {
                                SliderKind::OutputVolume => this.toggle_output_mute(cx),
                                SliderKind::InputVolume => this.toggle_input_mute(cx),
                                _ => {}
                            }
                        }),
                    )
                    .child(
                        svg()
                            .path(mute_icon_path)
                            .size(px(18.))
                            .text_color(if muted {
                                rgb(0xf38ba8)
                            } else {
                                rgb(0xffffff)
                            }),
                    ),
            );
        }

        row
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

impl Render for ControlWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let out_mute_icon = if self.output_muted {
            "icons/audio-volume-muted.svg"
        } else {
            "icons/audio-volume-high.svg"
        };
        let in_mute_icon = if self.input_muted {
            "icons/microphone-sensitivity-muted.svg"
        } else {
            "icons/audio-input-microphone.svg"
        };

        let body = div()
            .id("control-root")
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(4.))
            .p(px(PADDING_X))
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
                    let val = Self::value_from_x(kind, event.position.x.as_f32());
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
                None,
                cx,
            ))
            .child(self.render_slider_row(
                "kbd-brightness",
                SliderKind::KbdBrightness,
                "icons/input-keyboard.svg",
                "Keyboard Brightness",
                self.kbd_brightness,
                None,
                cx,
            ))
            .child(div().h(px(1.)).w_full().bg(rgba(0xffffff33)))
            .child(self.render_slider_row(
                "output-volume",
                SliderKind::OutputVolume,
                out_mute_icon,
                "Output Volume",
                self.output_volume,
                Some((out_mute_icon, self.output_muted)),
                cx,
            ))
            .child(self.render_slider_row(
                "input-volume",
                SliderKind::InputVolume,
                in_mute_icon,
                "Input Volume",
                self.input_volume,
                Some((in_mute_icon, self.input_muted)),
                cx,
            ));

        wrap_widget_animation_with_corners(
            "control-widget",
            self.close_started.is_some(),
            CONTROL_WIDGET_HEIGHT,
            self.flush_right,
            body,
        )
    }
}
