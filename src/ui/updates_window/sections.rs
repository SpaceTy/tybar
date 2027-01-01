use gpui::prelude::*;
use gpui::{div, px, svg, Context, FontWeight};

use crate::ui::popup::{corner_outline, header_icon_button};

use super::pacman::{spawn_cli_updater, HEADER_ROW_HEIGHT, STATUS_CARD_HEIGHT};
use super::{UpdatePhase, UpdatesWidget};

impl UpdatesWidget {
    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(HEADER_ROW_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("updates-icon-run")
                            .size(px(26.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(crate::config::text_color_alpha(0x1a)))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_password_prompt(window, cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/download.svg")
                                    .size(px(16.))
                                    .text_color(crate::config::accent_color()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color())
                            .child("Updates"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .child(header_icon_button(
                        "updates-open-cli",
                        "icons/terminal.svg",
                        15.0,
                        cx.listener(|this, _, window, cx| {
                            spawn_cli_updater();
                            this.start_close(window, cx);
                        }),
                    ))
                    .child(header_icon_button(
                        "updates-refresh",
                        "icons/refresh.svg",
                        15.0,
                        cx.listener(|this, _, _, cx| this.refresh(cx)),
                    )),
            )
    }

    pub(super) fn render_status_card(&self) -> impl IntoElement {
        let count = self.updates.len();
        let (status_title, status_sub, progress_opt, accent_color) = match &self.phase {
            UpdatePhase::Idle => {
                if count == 0 {
                    (
                        "System up to date".to_string(),
                        "No pending pacman updates".to_string(),
                        None,
                        crate::config::success_color(),
                    )
                } else {
                    (
                        format!("{count} update{} available", if count == 1 { "" } else { "s" }),
                        "Ready to update via pacman".to_string(),
                        None,
                        crate::config::accent_color(),
                    )
                }
            }
            UpdatePhase::Checking => (
                "Checking for updates...".to_string(),
                "Running checkupdates".to_string(),
                Some(0.35),
                crate::config::accent_color(),
            ),
            UpdatePhase::Updating { progress, step } => (
                format!("Updating... {}%", (progress * 100.0).round() as u32),
                step.clone(),
                Some(*progress),
                crate::config::accent_color(),
            ),
            UpdatePhase::AwaitingConfirm { progress, prompt } => (
                "Confirmation required".to_string(),
                prompt.clone(),
                Some(*progress),
                crate::config::danger_color(),
            ),
            UpdatePhase::Finished { ok, message } => (
                if *ok { "Update complete" } else { "Update stopped" }.to_string(),
                message.clone(),
                if *ok { Some(1.0) } else { None },
                if *ok {
                    crate::config::success_color()
                } else {
                    crate::config::danger_color()
                },
            ),
        };

        let card = div()
            .relative()
            .h(px(STATUS_CARD_HEIGHT))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .justify_between();
        corner_outline(card, crate::config::text_color_alpha(0x44), 9.0, 5.0)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent_color)
                            .child(status_title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(crate::config::text_color_alpha(0xa8))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(status_sub),
                    ),
            )
            .child(
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded(px(2.))
                    .bg(crate::config::text_color_alpha(0x1a))
                    .overflow_hidden()
                    .when_some(progress_opt, |el, p| {
                        el.child(
                            div()
                                .h_full()
                                .w(gpui::relative(p.clamp(0.02, 1.0)))
                                .rounded(px(2.))
                                .bg(accent_color),
                        )
                    }),
            )
    }
}
