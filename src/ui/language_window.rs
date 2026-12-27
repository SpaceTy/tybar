use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{div, px, rgba, Context, MouseButton, Render, Subscription, Window};

use crate::language::{
    find_next_unblocked, layout_name_to_flag, save_blocked_languages, switch_to_layout_index,
    KeyboardLayoutState,
};
use crate::ui::popup::{PopupCorners, PopupLifecycle};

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
    popup: PopupLifecycle,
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
        corners: PopupCorners,
    ) -> Self {
        let mut this = Self {
            layouts,
            current_idx,
            blocked,
            widget_height,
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
                    (crate::config::color_alpha(crate::config::ColorKey::Danger, 0x26), crate::config::danger_color())
                } else if is_active {
                    (crate::config::color_alpha(crate::config::ColorKey::Success, 0x26), crate::config::success_color())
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
                                        crate::config::color_alpha(crate::config::ColorKey::Danger, 0x40)
                                    } else if is_active {
                                        crate::config::color_alpha(crate::config::ColorKey::Success, 0x38)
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

        let body = PopupLifecycle::attach_swipe_handlers(
            self.popup
                .corners
                .apply_bottom_rounding(
                    div()
                        .id("language-widget-root")
                        .w_full()
                        .h_full()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .p(px(LANGUAGE_PADDING)),
                )
                .bg(crate::config::theme_color())
                .text_color(crate::config::text_color()),
            cx,
            |w| &mut w.popup,
        )
        .child(row);

        self.popup.wrap_panel("language-widget", widget_height, body)
    }
}
