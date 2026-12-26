use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, px, rgb, rgba, svg, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Render, Subscription, Window,
};

use crate::audio::{AudioDevice, AudioService};
use crate::ui::{wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION};

pub const SOUND_WIDGET_WIDTH: f32 = 350.0;
const SOUND_PADDING: f32 = 8.0;
const SOUND_GAP: f32 = 4.0;
const SOUND_ROW_HEIGHT: f32 = 66.0;
const SOUND_DIVIDER_HEIGHT: f32 = 1.0;
const SOUND_SECTION_HEADER_HEIGHT: f32 = 24.0;
const SOUND_DEVICE_ROW_HEIGHT: f32 = 32.0;

pub fn sound_widget_height(sink_count: usize, source_count: usize) -> f32 {
    let mut h = SOUND_PADDING * 2.0 + 2.0 * SOUND_ROW_HEIGHT + SOUND_GAP;
    if sink_count > 0 {
        h += SOUND_GAP
            + SOUND_DIVIDER_HEIGHT
            + SOUND_GAP
            + SOUND_SECTION_HEADER_HEIGHT
            + sink_count as f32 * SOUND_DEVICE_ROW_HEIGHT;
    }
    if source_count > 0 {
        h += SOUND_GAP
            + SOUND_DIVIDER_HEIGHT
            + SOUND_GAP
            + SOUND_SECTION_HEADER_HEIGHT
            + source_count as f32 * SOUND_DEVICE_ROW_HEIGHT;
    }
    h.round()
}

const TRACK_HEIGHT: f32 = 4.0;
const THUMB_SIZE: f32 = 18.0;
const ROW_PADDING_X: f32 = 12.0;
const ICON_BUTTON_SIZE: f32 = 32.0;
const ROW_GAP: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderKind {
    OutputVolume,
    InputVolume,
}

pub struct SoundWidget {
    output_volume: f64,
    output_muted: bool,
    input_volume: f64,
    input_muted: bool,
    sinks: Vec<AudioDevice>,
    sources: Vec<AudioDevice>,
    dragging_slider: Option<SliderKind>,
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    swipe_ignore: bool,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

impl SoundWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        sinks: Vec<AudioDevice>,
        sources: Vec<AudioDevice>,
        flush_right: bool,
    ) -> Self {
        let mut this = Self {
            output_volume: 0.0,
            output_muted: false,
            input_volume: 0.0,
            input_muted: false,
            sinks,
            sources,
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

        // Defer reading initial volume/mute values until after the first frame is presented.
        this.refresh_volumes(cx);

        this
    }

    fn refresh_volumes(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let (out_vol, out_mute, in_vol, in_mute) = cx
                .background_executor()
                .spawn(async move {
                    let out_vol = AudioService::get_sink_volume().ok();
                    let out_mute = AudioService::get_sink_mute().ok();
                    let in_vol = AudioService::get_source_volume().ok();
                    let in_mute = AudioService::get_source_mute().ok();
                    (out_vol, out_mute, in_vol, in_mute)
                })
                .await;

            let _ = this.update(cx, |this, cx| {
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
        let left = LEFT_CORNER_WIDTH + SOUND_PADDING + ROW_PADDING_X + ICON_BUTTON_SIZE + ROW_GAP;
        let right = LEFT_CORNER_WIDTH + SOUND_WIDGET_WIDTH - SOUND_PADDING - ROW_PADDING_X;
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
            SliderKind::OutputVolume => self.output_volume = clamped,
            SliderKind::InputVolume => self.input_volume = clamped,
        }
        cx.notify();

        cx.background_executor()
            .spawn(async move {
                let res = match kind {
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

    fn select_sink(&mut self, name: String, cx: &mut Context<Self>) {
        for sink in &mut self.sinks {
            sink.is_default = sink.name == name;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (out_vol, out_mute) = cx
                .background_executor()
                .spawn(async move {
                    if let Err(err) = AudioService::set_default_sink(&name) {
                        eprintln!("Failed to set default sink: {err:#}");
                    }
                    (
                        AudioService::get_sink_volume().ok(),
                        AudioService::get_sink_mute().ok(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = out_vol {
                    this.output_volume = v;
                }
                if let Some(m) = out_mute {
                    this.output_muted = m;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_source(&mut self, name: String, cx: &mut Context<Self>) {
        for source in &mut self.sources {
            source.is_default = source.name == name;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (in_vol, in_mute) = cx
                .background_executor()
                .spawn(async move {
                    if let Err(err) = AudioService::set_default_source(&name) {
                        eprintln!("Failed to set default source: {err:#}");
                    }
                    (
                        AudioService::get_source_volume().ok(),
                        AudioService::get_source_mute().ok(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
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
    }

    fn render_slider_row(
        &self,
        id: &'static str,
        kind: SliderKind,
        icon_path: &'static str,
        title: &'static str,
        value: f64,
        muted: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pct = value.clamp(0.0, 100.0);
        let fill_color = if muted {
            rgba(0xffffff4d)
        } else {
            rgb(0x3584e4)
        };
        let (track_left, track_right) = Self::slider_x_bounds();
        let track_width = (track_right - track_left).max(1.0);
        let thumb_offset = ((pct / 100.0) as f32 * (track_width - THUMB_SIZE)).max(0.0);
        let status_label = if muted {
            "Muted".to_string()
        } else {
            format!("{}%", pct.round() as u32)
        };
        let icon_btn_id = match kind {
            SliderKind::OutputVolume => "output-icon-mute-btn",
            SliderKind::InputVolume => "input-icon-mute-btn",
        };

        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PADDING_X))
            .h(px(SOUND_ROW_HEIGHT))
            .child(
                div()
                    .id(icon_btn_id)
                    .size(px(ICON_BUTTON_SIZE))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(0xffffff1a)))
                    .active(|style| style.opacity(0.7))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.swipe_ignore = true;
                            match kind {
                                SliderKind::OutputVolume => this.toggle_output_mute(cx),
                                SliderKind::InputVolume => this.toggle_input_mute(cx),
                            }
                        }),
                    )
                    .child(
                        svg()
                            .path(icon_path)
                            .size(px(20.))
                            .text_color(if muted {
                                rgb(0xf38ba8)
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
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xffffff))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if muted {
                                        rgb(0xf38ba8)
                                    } else {
                                        rgba(0xffffffaa)
                                    })
                                    .child(status_label),
                            ),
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

    fn render_device_section(
        &self,
        section_id: &'static str,
        title: &'static str,
        devices: &[AudioDevice],
        is_sink: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut container = div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .h(px(SOUND_SECTION_HEADER_HEIGHT))
                    .px(px(ROW_PADDING_X))
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffff80))
                    .child(title),
            );

        for (idx, device) in devices.iter().enumerate() {
            let name = device.name.clone();
            let desc = device.description.clone();
            let is_default = device.is_default;
            container = container.child(
                div()
                    .id((section_id, idx))
                    .h(px(SOUND_DEVICE_ROW_HEIGHT))
                    .px(px(ROW_PADDING_X))
                    .rounded_md()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(0xffffff14)))
                    .when(is_default, |el| el.bg(rgba(0x3584e426)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                            this.swipe_ignore = true;
                            if is_sink {
                                this.select_sink(name.clone(), cx);
                            } else {
                                this.select_source(name.clone(), cx);
                            }
                        }),
                    )
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(if is_default {
                                rgb(0x3584e4)
                            } else {
                                rgba(0xffffff33)
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(if is_default {
                                rgb(0xffffff)
                            } else {
                                rgba(0xffffffcc)
                            })
                            .child(desc),
                    ),
            );
        }

        container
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

impl Render for SoundWidget {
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

        let sink_count = self.sinks.len();
        let source_count = self.sources.len();

        let body = div()
            .id("sound-root")
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(SOUND_GAP))
            .p(px(SOUND_PADDING))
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
                "output-volume",
                SliderKind::OutputVolume,
                out_mute_icon,
                "Output Volume",
                self.output_volume,
                self.output_muted,
                cx,
            ))
            .child(self.render_slider_row(
                "input-volume",
                SliderKind::InputVolume,
                in_mute_icon,
                "Input Volume",
                self.input_volume,
                self.input_muted,
                cx,
            ))
            .when(sink_count > 0, |el| {
                el.child(div().h(px(SOUND_DIVIDER_HEIGHT)).w_full().bg(rgba(0xffffff33)))
                    .child(self.render_device_section(
                        "sink-device",
                        "Output Device",
                        &self.sinks,
                        true,
                        cx,
                    ))
            })
            .when(source_count > 0, |el| {
                el.child(div().h(px(SOUND_DIVIDER_HEIGHT)).w_full().bg(rgba(0xffffff33)))
                    .child(self.render_device_section(
                        "source-device",
                        "Input Device",
                        &self.sources,
                        false,
                        cx,
                    ))
            });

        wrap_widget_animation_with_corners(
            "sound-widget",
            self.close_started.is_some(),
            sound_widget_height(sink_count, source_count),
            self.flush_right,
            body,
        )
    }
}
