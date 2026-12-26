use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, px, rgb, rgba, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Render, Subscription, Window,
};

use crate::language::{
    find_next_unblocked, layout_name_to_flag, save_blocked_languages, switch_to_layout_index,
    KeyboardLayoutState,
};
use crate::ui::{
    finish_swipe_close, update_swipe_close_drag, wrap_widget_animation_with_corners,
    WIDGET_CLOSE_DURATION,
};

pub const LANGUAGE_PADDING: f32 = 12.0;
pub const LANGUAGE_CIRCLE_SIZE: f32 = 42.0;
pub const LANGUAGE_CIRCLE_GAP: f32 = 10.0;
pub const LANGUAGE_EMPTY_WIDTH: f32 = 180.0;

pub fn language_widget_width(layout_count: usize) -> f32 {
    let content = if layout_count == 0 {
        LANGUAGE_EMPTY_WIDTH
    } else {
        layout_count as f32 * LANGUAGE_CIRCLE_SIZE
            + layout_count.saturating_sub(1) as f32 * LANGUAGE_CIRCLE_GAP
    };
    (LANGUAGE_PADDING * 2.0 + content).round()
}

pub fn language_widget_height(_layout_count: usize, max_height: f32) -> f32 {
    (LANGUAGE_PADDING * 2.0 + LANGUAGE_CIRCLE_SIZE)
        .min(max_height)
        .round()
}

pub struct LanguageWidget {
    layouts: Vec<String>,
    current_idx: usize,
    blocked: HashSet<String>,
    widget_height: f32,
    mouse_down: bool,
    swipe_start_y: Option<f32>,
    was_active: bool,
    close_started: Option<Instant>,
    flush_left: bool,
    _subscriptions: Vec<Subscription>,
}

impl LanguageWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        layouts: Vec<String>,
        current_idx: usize,
        blocked: HashSet<String>,
        widget_height: f32,
        flush_left: bool,
    ) -> Self {
        let mut this = Self {
            layouts,
            current_idx,
            blocked,
            widget_height,
            mouse_down: false,
            swipe_start_y: None,
            was_active: window.is_window_active(),
            close_started: None,
            flush_left,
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
                        Ok(stop) => stop,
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

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_started.is_some() {
            return;
        }
        self.close_started = Some(Instant::now());
        cx.notify();

        let close_duration = WIDGET_CLOSE_DURATION;
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(close_duration).await;
            let _ = cx.update(|window, _| {
                window.remove_window();
            });
        })
        .detach();
    }

    fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(start_y) = self.swipe_start_y.take() {
            if finish_swipe_close(start_y, y) {
                self.mouse_down = false;
                self.start_close(window, cx);
                return;
            }
            cx.notify();
        }
        self.mouse_down = false;
    }

    fn unblocked_count(&self) -> usize {
        self.layouts
            .iter()
            .filter(|name| !self.blocked.contains(*name))
            .count()
    }

    pub fn set_current_idx(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.layouts.len() && self.current_idx != idx {
            self.current_idx = idx;
            cx.notify();
        }
    }

    fn toggle_block(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(name) = self.layouts.get(idx).cloned() else {
            return;
        };
        if self.blocked.contains(&name) {
            self.blocked.remove(&name);
        } else {
            // Keep at least one language unblocked.
            if self.unblocked_count() <= 1 {
                return;
            }
            self.blocked.insert(name);
            // If blocking the active layout, switch immediately to the next unblocked one.
            if idx == self.current_idx {
                let state = KeyboardLayoutState {
                    names: self.layouts.clone(),
                    current_idx: self.current_idx,
                };
                if let Some(next_idx) = find_next_unblocked(&state, &self.blocked, true) {
                    if next_idx != self.current_idx {
                        self.current_idx = next_idx;
                        switch_to_layout_index(next_idx);
                    }
                }
            }
        }
        save_blocked_languages(&self.blocked);
        cx.notify();
    }
}

impl Render for LanguageWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let widget_height = self.widget_height;
        let unblocked_count = self.unblocked_count();

        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(LANGUAGE_CIRCLE_GAP));

        if self.layouts.is_empty() {
            row = row.child(
                div()
                    .h(px(LANGUAGE_CIRCLE_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgba(0xffffff80))
                    .child("No layouts"),
            );
        } else {
            for (idx, name) in self.layouts.iter().enumerate() {
                let is_active = idx == self.current_idx;
                let is_blocked = self.blocked.contains(name);
                let is_last_unblocked = !is_blocked && unblocked_count <= 1;
                let flag = layout_name_to_flag(name);

                let (circle_bg, border_color) = if is_blocked {
                    (rgba(0xf38ba826), rgb(0xf38ba8))
                } else if is_active {
                    (rgba(0xa6e3a126), rgb(0xa6e3a1))
                } else {
                    (rgba(0xffffff18), rgba(0xffffff33))
                };

                row = row.child(
                    div()
                        .id(("language-circle", idx))
                        .w(px(LANGUAGE_CIRCLE_SIZE))
                        .h(px(LANGUAGE_CIRCLE_SIZE))
                        .rounded_full()
                        .bg(circle_bg)
                        .border_2()
                        .border_color(border_color)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_lg()
                        .when(is_blocked, |el| el.opacity(0.45))
                        .when(!is_last_unblocked, |el| {
                            el.cursor_pointer()
                                .hover(|s| {
                                    s.bg(if is_blocked {
                                        rgba(0xf38ba840)
                                    } else if is_active {
                                        rgba(0xa6e3a138)
                                    } else {
                                        rgba(0xffffff28)
                                    })
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_block(idx, cx);
                                    }),
                                )
                        })
                        .child(flag),
                );
            }
        }

        let body = div()
            .id("language-widget-root")
            .w_full()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .p(px(LANGUAGE_PADDING))
            .when(self.flush_left, |el| el.rounded_br(px(12.)))
            .when(!self.flush_left, |el| el.rounded_b(px(12.)))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.mouse_down = true;
                    this.swipe_start_y = Some(event.position.y.as_f32());
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _window, cx| {
                if let Some(start_y) = this.swipe_start_y {
                    if update_swipe_close_drag(start_y, event.position.y.as_f32(), widget_height) {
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
            .child(row);

        wrap_widget_animation_with_corners(
            "language-widget",
            self.close_started.is_some(),
            widget_height,
            self.flush_left,
            body,
        )
    }
}
