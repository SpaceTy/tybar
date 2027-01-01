use gpui::prelude::*;
use gpui::{div, px, rgba, Context, FontWeight, MouseButton, MouseDownEvent};

use super::state::{
    TIME_GAP, TIME_PICKER_MAX_ROWS, TIME_PICKER_ROW_HEIGHT, TIME_PICKER_SEARCH_HEIGHT,
    TIME_WORLD_DISPLAY_HEIGHT, TIME_WORLD_HEADER_HEIGHT,
};
use super::TimeWidget;

impl TimeWidget {
    pub(super) fn render_world_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .h(px(TIME_WORLD_HEADER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(crate::config::text_color_alpha(0x99))
                    .child("WORLD CLOCK"),
            )
            .child(
                div()
                    .id("world-change")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(crate::config::accent_color())
                    .bg(if self.hovered_id == Some("world-change") || self.picker_open {
                        crate::config::accent_color_alpha(0x22)
                    } else {
                        rgba(0x00000000)
                    })
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.hovered_id = if *hovered { Some("world-change") } else { None };
                        cx.notify();
                    }))
                    .child(if self.picker_open { "Done" } else { "Change" })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_picker(window, cx))),
            )
    }

    pub(super) fn render_world_display(
        &self,
        current_region: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("world-display")
            .w_full()
            .h(px(TIME_WORLD_DISPLAY_HEIGHT))
            .flex_shrink_0()
            .px(px(8.))
            .rounded(px(8.))
            .bg(crate::config::text_color_alpha(0x0f))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .hover(|s| s.bg(crate::config::text_color_alpha(0x1a)))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_picker(window, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(crate::config::text_color())
                            .child(current_region),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0x88))
                            .child(self.world_reading.meta.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(crate::config::clock_color())
                    .child(self.world_reading.time.clone()),
            )
    }

    pub(super) fn render_picker_section(
        &self,
        all_matches: Vec<(&'static str, &'static str)>,
        current_tz: &str,
        picker_progress: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let matches: Vec<(&'static str, &'static str)> =
            all_matches.into_iter().take(TIME_PICKER_MAX_ROWS).collect();
        let cursor_visible = self.cursor_visible;
        let make_cursor_bar = || {
            div()
                .w(px(1.5))
                .h(px(13.))
                .rounded(px(1.))
                .bg(if cursor_visible {
                    crate::config::accent_color()
                } else {
                    rgba(0x00000000)
                })
        };

        let picker_rows_height = matches.len().max(1) as f32 * TIME_PICKER_ROW_HEIGHT;
        let picker_full_height = TIME_PICKER_SEARCH_HEIGHT + TIME_GAP + picker_rows_height;
        div()
            .w_full()
            .h(px((picker_full_height * picker_progress).max(0.0)))
            .flex_shrink_0()
            .overflow_hidden()
            .opacity(picker_progress)
            .flex()
            .flex_col()
            .gap(px(TIME_GAP))
            .child(
                div()
                    .id("world-search-field")
                    .w_full()
                    .h(px(TIME_PICKER_SEARCH_HEIGHT))
                    .flex_shrink_0()
                    .px(px(8.))
                    .rounded(px(6.))
                    .cursor_text()
                    .bg(crate::config::text_color_alpha(0x14))
                    .border_1()
                    .border_color(if self.search_focused {
                        crate::config::accent_color_alpha(0x88)
                    } else {
                        crate::config::text_color_alpha(0x14)
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_xs()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.popup.set_mouse_down(true);
                            this.popup.cancel_swipe();
                            this.focus_search(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .when(self.search_query.is_empty(), |el| {
                        el.when(self.search_focused, |el| el.child(make_cursor_bar()))
                            .child(
                                div()
                                    .text_color(crate::config::text_color_alpha(0x66))
                                    .child("Type city or region…"),
                            )
                    })
                    .when(!self.search_query.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(crate::config::text_color())
                                .child(self.search_query.clone()),
                        )
                        .when(self.search_focused, |el| el.child(make_cursor_bar()))
                    }),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .when(matches.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .h(px(TIME_PICKER_ROW_HEIGHT))
                                .flex()
                                .items_center()
                                .px(px(8.))
                                .text_xs()
                                .text_color(crate::config::text_color_alpha(0x66))
                                .child("No matching regions"),
                        )
                    })
                    .children(matches.into_iter().map(|(name, tz)| {
                        let is_selected = tz == current_tz;
                        let is_hovered = self.hovered_region == Some(tz);
                        div()
                            .id(tz)
                            .w_full()
                            .h(px(TIME_PICKER_ROW_HEIGHT))
                            .px(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .bg(if is_selected {
                                crate::config::accent_color_alpha(0x26)
                            } else if is_hovered {
                                crate::config::text_color_alpha(0x14)
                            } else {
                                rgba(0x00000000)
                            })
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    this.hovered_region = Some(tz);
                                } else if this.hovered_region == Some(tz) {
                                    this.hovered_region = None;
                                }
                                cx.notify();
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_region(tz, window, cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(if is_selected {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if is_selected {
                                        crate::config::accent_color()
                                    } else {
                                        crate::config::text_color()
                                    })
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(crate::config::text_color_alpha(0x66))
                                    .child(tz),
                            )
                    })),
            )
    }
}
