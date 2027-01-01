use std::sync::Arc;

use gpui::prelude::*;
use gpui::{div, img, px, rgba, Context, MouseButton, MouseUpEvent, Render, Window};

use crate::launcher::AppEntry;
use crate::ui::popup::horizontal_divider;

use super::chrome::render_cast_preview_pane;
use super::sizing::{
    launcher_target_window_size, launcher_visible_range, launcher_widget_height, picker_width,
    LAUNCHER_EMPTY_HEIGHT, LAUNCHER_GAP, LAUNCHER_PADDING, LAUNCHER_ROW_HEIGHT,
};
use super::LauncherWidget;

impl Render for LauncherWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.load_preview(window, cx);
        if !self.popup.is_closing() {
            let corners = self.popup.corners;
            let (target_w, target_h) = *self.cached_target_size.get_or_insert_with(|| {
                if let Some(choice) = &self.choice {
                    let width = picker_width(
                        &self.results,
                        &self.query,
                        self.selected_idx,
                        window.text_system(),
                        choice.title,
                        choice.checked.is_some(),
                        choice.preview.is_some(),
                    );
                    return (
                        width + corners.extra_width(),
                        launcher_widget_height(self.results.len(), crate::launcher_max_height(cx)),
                    );
                }
                launcher_target_window_size(
                    &self.results,
                    &self.query,
                    self.selected_idx,
                    corners,
                    window,
                    cx,
                )
            });
            self.resize_anim.tick(target_w, target_h, window, cx);
        }

        let (scroll_start, visible_count) =
            launcher_visible_range(self.results.len(), self.selected_idx);
        let visible_items: Vec<(usize, Arc<AppEntry>)> = self
            .results
            .iter()
            .enumerate()
            .skip(scroll_start)
            .take(visible_count)
            .map(|(i, a)| (i, Arc::clone(a)))
            .collect();

        let preview = self.choice.as_ref().and_then(|c| c.preview.as_ref());
        let mut list = div()
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();

        if visible_items.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .h(px(LAUNCHER_EMPTY_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(crate::config::text_color_alpha(0x80))
                    .child("No results"),
            );
        } else {
            for (idx, app) in visible_items {
                let is_selected = idx == self.selected_idx;
                let check = self
                    .choice
                    .as_ref()
                    .and_then(|c| c.checked.as_ref())
                    .map(|items| if items.contains(&app.identifier) { "☑" } else { "☐" });
                let app_to_launch = Arc::clone(&app);
                let subtext = app.subtext.clone();
                let icon_path = app.icon_path.clone();
                let app_name = app.name.clone();

                list = list.child(
                    div()
                        .id(("launcher-row", idx))
                        .when(preview.is_some(), |row| {
                            row.on_hover(cx.listener(move |this, over: &bool, _, cx| {
                                if *over && this.selected_idx != idx && idx < this.results.len() {
                                    this.selected_idx = idx;
                                    this.cached_target_size = None;
                                    cx.notify();
                                }
                            }))
                        })
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .h(px(LAUNCHER_ROW_HEIGHT))
                        .flex_none()
                        .px(px(12.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(8.))
                        .bg(if is_selected {
                            crate::config::text_color_alpha(0x0f)
                        } else {
                            rgba(0x00000000)
                        })
                        .border_l_2()
                        .border_color(if is_selected {
                            crate::config::text_color()
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(crate::config::text_color_alpha(0x0a)))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                                if this.popup.is_tap(event.position.y.as_f32(), 8.0) {
                                    if this.toggle_source(&app_to_launch.identifier, cx) {
                                        this.popup.cancel_swipe();
                                        this.popup.set_mouse_down(false);
                                        return;
                                    }
                                    this.activate_app(&app_to_launch);
                                    this.popup.cancel_swipe();
                                    this.popup.set_mouse_down(false);
                                    this.start_close(window, cx);
                                }
                            }),
                        )
                        .child(
                            div()
                                .size(px(24.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when_some(check, |el, mark| {
                                    el.text_color(crate::config::accent_color()).child(mark)
                                })
                                .when_some(icon_path, |el, path| {
                                    el.child(img(path).w(px(24.)).h(px(24.)))
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(crate::config::text_color())
                                        .w_full()
                                        .truncate()
                                        .child(app_name),
                                )
                                .when(!subtext.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .pr(px(4.))
                                            .text_size(px(10.))
                                            .text_color(crate::config::text_color_alpha(0x99))
                                            .child(subtext),
                                    )
                                }),
                        ),
                );
            }
        }

        let content = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(LAUNCHER_PADDING))
            .flex()
            .flex_col()
            .gap(px(LAUNCHER_GAP))
            .child(self.render_search_bar(cx))
            .child(horizontal_divider())
            .child(list);

        let preview_item = preview.zip(self.results.get(self.selected_idx));
        let panel = self
            .popup
            .panel_body("launcher-panel", cx)
            .flex_row()
            .min_w_0()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .when_some(preview_item, |el, (preview, app)| {
                el.child(render_cast_preview_pane(preview, &app.identifier))
            })
            .child(content);

        self.popup.wrap_viewport("launcher-widget", window, panel)
    }
}
