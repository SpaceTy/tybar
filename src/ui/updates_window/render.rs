use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, px, rgba, svg, AnimationExt, AnyElement, Context, FontWeight, KeyDownEvent, MouseButton,
    Render, Window,
};

use crate::config::ColorKey;
use crate::ui::popup::horizontal_divider;

use super::pacman::{
    ACTION_ROW_HEIGHT, EMPTY_HEIGHT, GAP, MAX_VISIBLE_ROWS, PADDING_BOTTOM, PADDING_TOP, PADDING_X,
    ROW_HEIGHT, UPDATES_WIDGET_WIDTH,
};
use super::{UpdatePhase, UpdatesWidget};

impl UpdatesWidget {
    fn render_action_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if matches!(self.phase, UpdatePhase::AwaitingConfirm { .. }) {
            return Some(
                div()
                    .h(px(ACTION_ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("updates-confirm-yes")
                            .flex_1()
                            .h_full()
                            .rounded(px(7.))
                            .bg(crate::config::color_alpha(ColorKey::Success, 0xcc))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, _, cx| this.respond_to_prompt(true, cx)))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(crate::config::background_color())
                                    .child("Yes"),
                            ),
                    )
                    .child(
                        div()
                            .id("updates-confirm-no")
                            .flex_1()
                            .h_full()
                            .rounded(px(7.))
                            .bg(crate::config::color_alpha(ColorKey::Danger, 0xcc))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, _, cx| this.respond_to_prompt(false, cx)))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(crate::config::background_color())
                                    .child("No"),
                            ),
                    )
                    .into_any_element(),
            );
        }

        if !self.prompting_password {
            return None;
        }
        let masked = if self.password_input.is_empty() {
            "Enter sudo password...".to_string()
        } else {
            "•".repeat(self.password_input.chars().count())
        };
        let text_color = if self.password_input.is_empty() {
            crate::config::text_color_alpha(0x66)
        } else {
            crate::config::text_color()
        };

        Some(
            div()
                .h(px(ACTION_ROW_HEIGHT))
                .flex()
                .flex_row()
                .gap(px(6.))
                .child(
                    div()
                        .id("updates-password-input")
                        .flex_1()
                        .h_full()
                        .px(px(10.))
                        .rounded(px(7.))
                        .bg(crate::config::text_color_alpha(0x14))
                        .border_1()
                        .border_color(crate::config::accent_color_alpha(0x88))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(text_color)
                                .whitespace_nowrap()
                                .child(masked),
                        ),
                )
                .child(
                    div()
                        .id("updates-password-submit")
                        .px(px(12.))
                        .h_full()
                        .rounded(px(7.))
                        .bg(crate::config::accent_color_alpha(0xcc))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .active(|s| s.opacity(0.75))
                        .on_click(cx.listener(|this, _, _, cx| this.submit_password(cx)))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(crate::config::background_color())
                                .child("Run"),
                        ),
                )
                .child(
                    div()
                        .id("updates-password-cancel")
                        .size(px(ACTION_ROW_HEIGHT))
                        .rounded(px(7.))
                        .bg(crate::config::text_color_alpha(0x1a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(crate::config::text_color_alpha(0x28)))
                        .active(|s| s.opacity(0.75))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_password_prompt(cx)))
                        .child(
                            svg()
                                .path("icons/close.svg")
                                .size(px(13.))
                                .text_color(crate::config::text_color()),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for UpdatesWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let real_height = window.viewport_size().height.as_f32();
        if real_height > 0.0 {
            self.window_height = real_height;
        }

        let is_awaiting_confirm = matches!(self.phase, UpdatePhase::AwaitingConfirm { .. });
        let header = self.render_header(cx);
        let status_card = self.render_status_card();
        let action_row = self.render_action_row(cx);

        let list_section = if self.updates.is_empty() {
            div()
                .h(px(EMPTY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(crate::config::text_color_alpha(0x88))
                .child("No pending packages")
                .into_any_element()
        } else {
            let mut list = div()
                .id("updates-list")
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .max_h(px(MAX_VISIBLE_ROWS as f32 * ROW_HEIGHT));
            for (idx, pkg) in self.updates.iter().enumerate() {
                let is_hovered = self.hovered_index == Some(idx);
                list = list.child(
                    div()
                        .id(("update-pkg", idx))
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(6.))
                        .rounded(px(6.))
                        .bg(if is_hovered {
                            crate::config::text_color_alpha(0x16)
                        } else {
                            rgba(0x00000000)
                        })
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                if this.hovered_index != Some(idx) {
                                    this.hovered_index = Some(idx);
                                    cx.notify();
                                }
                            } else if this.hovered_index == Some(idx) {
                                this.hovered_index = None;
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(crate::config::text_color())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(pkg.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(crate::config::text_color_alpha(0x88))
                                .whitespace_nowrap()
                                .child(format!("{} → {}", pkg.current, pkg.next)),
                        ),
                );
            }
            list.into_any_element()
        };

        let panel = self
            .popup
            .panel_body("updates-widget-panel", cx)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .w(px(UPDATES_WIDGET_WIDTH))
            .px(px(PADDING_X))
            .pt(px(PADDING_TOP))
            .pb(px(PADDING_BOTTOM))
            .gap(px(GAP))
            .child(header)
            .child(status_card)
            .when_some(action_row, |el, row| el.child(row))
            .child(horizontal_divider())
            .child(list_section);

        let panel = if is_awaiting_confirm {
            panel
                .with_animation(
                    "updates-confirm-blink",
                    gpui::Animation::new(Duration::from_millis(800)).repeat(),
                    |el, delta| {
                        let wave = (delta * std::f32::consts::TAU).sin();
                        el.opacity(0.6 + 0.4 * (0.5 + 0.5 * wave))
                    },
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };

        self.popup
            .wrap_panel("updates-widget-body", self.window_height, panel)
    }
}
