use gpui::prelude::*;
use gpui::{div, px, rgba, Context, MouseButton, Render, Window};

use crate::clipboard::ClipboardEntry;
use crate::config::{text_color, text_color_alpha};
use crate::ui::popup::{horizontal_divider, vertical_divider};

use super::preview::{preview_line, render_image_preview};
use super::{
    ClipboardWidget, CLIPBOARD_DIVIDER_HEIGHT, CLIPBOARD_EMPTY_HEIGHT, CLIPBOARD_GAP,
    CLIPBOARD_MAX_VISIBLE_ROWS, CLIPBOARD_PADDING, CLIPBOARD_PREVIEW_WIDTH, CLIPBOARD_ROW_GAP,
    CLIPBOARD_ROW_HEIGHT, CLIPBOARD_SEARCH_HEIGHT,
};

impl Render for ClipboardWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preview_t = self.sync_size(window, cx);
        let text = text_color();
        let muted = text_color_alpha(0x66);
        let subtext_color = text_color_alpha(0x99);

        let search = div()
            .id("clipboard-search")
            .flex_none()
            .h(px(CLIPBOARD_SEARCH_HEIGHT))
            .w_full()
            .px(px(14.0))
            .rounded(px(10.0))
            .bg(text_color_alpha(0x08))
            .border_1()
            .border_color(text_color_alpha(0x0f))
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(13.0))
                    .text_color(if self.query.is_empty() { muted } else { text })
                    .child(if self.query.is_empty() {
                        "Search clipboard...".to_string()
                    } else {
                        self.query.clone()
                    }),
            );

        let body = if self.items.is_empty() {
            div()
                .flex_none()
                .h(px(CLIPBOARD_EMPTY_HEIGHT))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(text_color_alpha(0x80))
                .child("No Results")
                .into_any_element()
        } else {
            let start = if self.selected_idx >= CLIPBOARD_MAX_VISIBLE_ROWS {
                self.selected_idx + 1 - CLIPBOARD_MAX_VISIBLE_ROWS
            } else {
                0
            };
            let visible_items: Vec<(usize, ClipboardEntry)> = self
                .items
                .iter()
                .enumerate()
                .skip(start)
                .take(CLIPBOARD_MAX_VISIBLE_ROWS)
                .map(|(i, e)| (i, e.clone()))
                .collect();

            div()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(CLIPBOARD_ROW_GAP))
                .children(visible_items.into_iter().map(|(idx, entry)| {
                    let preview = preview_line(&entry);
                    let subtext = entry.subtext.clone();
                    let is_selected = idx == self.selected_idx;

                    div()
                        .id(("clipboard-row", idx))
                        .flex_none()
                        .h(px(CLIPBOARD_ROW_HEIGHT))
                        .w_full()
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(if is_selected {
                            text_color_alpha(0x0f)
                        } else {
                            rgba(0x00000000)
                        })
                        .border_l_2()
                        .border_color(if is_selected { text } else { rgba(0x00000000) })
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(text_color_alpha(0x0a)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.activate_selected(idx, window, cx);
                        }))
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(13.0))
                                .text_color(text)
                                .child(preview),
                        )
                        .when(!subtext.is_empty(), |el| {
                            el.child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(10.0))
                                    .text_color(subtext_color)
                                    .child(subtext),
                            )
                        })
                }))
                .into_any_element()
        };

        let list_col = div()
            .flex_none()
            .w(px(self.widget_width))
            .h(px(self.widget_height))
            .p(px(CLIPBOARD_PADDING))
            .flex()
            .flex_col()
            .gap(px(CLIPBOARD_GAP))
            .child(search)
            .child(horizontal_divider())
            .child(body);

        let show_preview = preview_t > 0.005 && self.last_image_path.is_some();
        let preview_w = (CLIPBOARD_PREVIEW_WIDTH * preview_t).round();

        let panel = self
            .popup
            .panel_body("clipboard-panel", cx)
            .flex_row()
            .h(px(self.widget_height))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .when(show_preview, |el| {
                let path = self.last_image_path.clone().unwrap();
                el.child(render_image_preview(
                    path,
                    self.prev_image_path.clone(),
                    self.preview_scroll_anim.value(),
                    self.preview_scroll_dir,
                    self.widget_height,
                    preview_w,
                ))
                .child(vertical_divider().h_full())
            })
            .child(list_col);

        let visible_panel_w = if show_preview {
            self.widget_width + preview_w + CLIPBOARD_DIVIDER_HEIGHT
        } else {
            self.widget_width
        };
        let wrapped_w = visible_panel_w + self.popup.corners.extra_width();
        let wrapped = self
            .popup
            .wrap_panel("clipboard-popup", self.widget_height, panel);

        div()
            .w_full()
            .h(px(self.widget_height))
            .flex()
            .flex_row()
            .justify_end()
            .child(
                div()
                    .flex_none()
                    .w(px(wrapped_w))
                    .h(px(self.widget_height))
                    .child(wrapped),
            )
    }
}
