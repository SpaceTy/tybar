use std::path::{Path, PathBuf};

use gpui::prelude::*;
use gpui::{
    div, img, px, rgba, Context, FocusHandle, Focusable, KeyDownEvent, MouseButton, ObjectFit,
    Render, Subscription, Window,
};

use crate::clipboard::{
    copy_entry, query_clipboard, remove_entry, ClipboardEntry, DEFAULT_CLIPBOARD_LIMIT,
};
use crate::config::{text_color, text_color_alpha, theme_color};
use crate::ui::popup::{PopupCorners, PopupLifecycle, ProgressAnimator, ResizeAnimator};
use crate::ui::{WIDGET_CLOSE_DURATION, WIDGET_OPEN_DURATION};

pub const CLIPBOARD_WIDTH: f32 = 380.0;
pub const CLIPBOARD_PREVIEW_WIDTH: f32 = 280.0;
pub const CLIPBOARD_PADDING: f32 = 14.0;
pub const CLIPBOARD_SEARCH_HEIGHT: f32 = 36.0;
pub const CLIPBOARD_GAP: f32 = 10.0;
pub const CLIPBOARD_DIVIDER_HEIGHT: f32 = 1.0;
pub const CLIPBOARD_ROW_HEIGHT: f32 = 48.0;
pub const CLIPBOARD_ROW_GAP: f32 = 4.0;
pub const CLIPBOARD_EMPTY_HEIGHT: f32 = 64.0;
pub const CLIPBOARD_MAX_VISIBLE_ROWS: usize = 6;

pub fn clipboard_widget_height(item_count: usize, max_height: f32) -> f32 {
    let body = if item_count == 0 {
        CLIPBOARD_EMPTY_HEIGHT
    } else {
        let visible = item_count.min(CLIPBOARD_MAX_VISIBLE_ROWS);
        visible as f32 * CLIPBOARD_ROW_HEIGHT
            + visible.saturating_sub(1) as f32 * CLIPBOARD_ROW_GAP
    };
    let total = CLIPBOARD_PADDING * 2.0
        + CLIPBOARD_SEARCH_HEIGHT
        + CLIPBOARD_GAP
        + CLIPBOARD_DIVIDER_HEIGHT
        + CLIPBOARD_GAP
        + body;
    total.min(max_height).round()
}

fn image_preview_path(entry: &ClipboardEntry) -> Option<PathBuf> {
    if entry.preview.trim().is_empty() {
        return None;
    }
    let path = Path::new(entry.preview.trim());
    if entry.preview_type == "file" || is_image_ext(path) {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
    }
    None
}

fn is_image_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
    )
}

fn preview_line(entry: &ClipboardEntry) -> String {
    let source = if !entry.text.trim().is_empty() {
        &entry.text
    } else {
        &entry.preview
    };
    let collapsed = source.replace(['\r', '\n', '\t'], " ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        if entry.preview_type == "file" {
            return "[Image]".to_string();
        }
        return "[Empty]".to_string();
    }
    if trimmed.chars().count() > 52 {
        let mut s: String = trimmed.chars().take(52).collect();
        s.push('…');
        s
    } else {
        trimmed.to_string()
    }
}

pub struct ClipboardWidget {
    query: String,
    items: Vec<ClipboardEntry>,
    selected_idx: usize,
    focus_handle: FocusHandle,
    widget_width: f32,
    widget_height: f32,
    max_height: f32,
    resize: ResizeAnimator,
    preview_anim: ProgressAnimator,
    preview_target: f32,
    preview_scroll_anim: ProgressAnimator,
    preview_scroll_dir: f32,
    prev_image_path: Option<PathBuf>,
    last_image_path: Option<PathBuf>,
    last_selected_idx: usize,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for ClipboardWidget {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub enum ClipboardStart {
    Prewarm(futures::channel::oneshot::Sender<()>),
    Cold,
    Reopen,
}

impl ClipboardWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        items: Vec<ClipboardEntry>,
        widget_width: f32,
        max_height: f32,
        corners: PopupCorners,
        start: ClipboardStart,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let hidden = matches!(start, ClipboardStart::Prewarm(_));
        if !hidden {
            focus_handle.focus(window, cx);
        }
        let widget_height = clipboard_widget_height(items.len(), max_height);
        let initial_img = items.first().and_then(image_preview_path);
        let preview_target = if initial_img.is_some() { 1.0 } else { 0.0 };
        let preview_anim = ProgressAnimator::new(preview_target);

        let mut this = Self {
            query: String::new(),
            items,
            selected_idx: 0,
            focus_handle,
            widget_width,
            widget_height,
            max_height,
            resize: ResizeAnimator::default(),
            preview_anim,
            preview_target,
            preview_scroll_anim: ProgressAnimator::new(1.0),
            preview_scroll_dir: 1.0,
            prev_image_path: None,
            last_image_path: initial_img,
            last_selected_idx: 0,
            popup: PopupLifecycle::new(window, corners).retained(hidden),
            _subscriptions: Vec::new(),
        };

        match start {
            ClipboardStart::Prewarm(ready) => {
                PopupLifecycle::prewarm(window, ready);
                return this;
            }
            ClipboardStart::Cold => this.popup.prepare_open(window, cx, |w| &mut w.popup),
            ClipboardStart::Reopen => {}
        }

        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        this
    }

    pub fn is_hidden(&self) -> bool {
        self.popup.is_hidden()
    }

    pub fn is_open(&self) -> bool {
        !self.popup.is_closing()
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub fn set_items(&mut self, items: Vec<ClipboardEntry>, cx: &mut Context<Self>) {
        if !self.query.is_empty() || self.popup.is_closing() {
            return;
        }
        self.items = items;
        if self.selected_idx >= self.items.len() {
            self.selected_idx = self.items.len().saturating_sub(1);
        }
        cx.notify();
    }

    fn sync_size(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let current_img = self
            .items
            .get(self.selected_idx)
            .and_then(image_preview_path);
        if let Some(ref new_path) = current_img {
            if self.last_image_path.as_ref() != Some(new_path) {
                if let Some(old_path) = self.last_image_path.take() {
                    self.prev_image_path = Some(old_path);
                    self.preview_scroll_dir = if self.selected_idx >= self.last_selected_idx {
                        1.0
                    } else {
                        -1.0
                    };
                    self.preview_scroll_anim = ProgressAnimator::new(0.0);
                    self.preview_scroll_anim.animate_to(
                        1.0,
                        WIDGET_OPEN_DURATION,
                        true,
                        window,
                        cx,
                    );
                }
                self.last_image_path = Some(new_path.clone());
            }
        }
        self.last_selected_idx = self.selected_idx;
        let _ = self.preview_scroll_anim.tick(window, cx);
        if !self.preview_scroll_anim.is_animating() && self.preview_scroll_anim.value() >= 0.999 {
            self.prev_image_path = None;
        }
        let target_progress = if current_img.is_some() { 1.0 } else { 0.0 };
        if (target_progress - self.preview_target).abs() > 0.001 {
            self.preview_target = target_progress;
            let opening = target_progress > 0.5;
            self.preview_anim.animate_to(
                target_progress,
                if opening {
                    WIDGET_OPEN_DURATION
                } else {
                    WIDGET_CLOSE_DURATION
                },
                opening,
                window,
                cx,
            );
        }
        let _ = self.preview_anim.tick(window, cx);
        let t = self.preview_anim.value();

        if !self.popup.is_closing() {
            let target_h = clipboard_widget_height(self.items.len(), self.max_height);
            self.widget_height = target_h;
            // Keep the Wayland surface width fixed so the main list panel never
            // shifts or clips when the preview panel slides open/closed.
            let full_w = self.widget_width
                + CLIPBOARD_PREVIEW_WIDTH
                + CLIPBOARD_DIVIDER_HEIGHT
                + self.popup.corners.extra_width();
            self.resize.tick(full_w, target_h, window, cx);
        }
        t
    }

    fn refresh_query(&mut self, cx: &mut Context<Self>) {
        let q = self.query.clone();
        let q_bg = q.clone();
        cx.spawn(async move |this, cx| {
            let items = cx
                .background_executor()
                .spawn(async move { query_clipboard(&q_bg, DEFAULT_CLIPBOARD_LIMIT) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.query != q {
                    return;
                }
                this.items = items;
                this.selected_idx = 0;
                cx.notify();
            });
        })
        .detach();
    }

    fn activate_selected(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.items.get(idx) {
            copy_entry(entry, &self.query);
            self.start_close(window, cx);
        }
    }

    fn remove_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.items.len() {
            return;
        }
        let entry = self.items.remove(idx);
        remove_entry(&entry, &self.query);
        if self.selected_idx >= self.items.len() && self.selected_idx > 0 {
            self.selected_idx -= 1;
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => {
                self.start_close(window, cx);
            }
            "enter" => {
                self.activate_selected(self.selected_idx, window, cx);
            }
            "up" => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                    cx.notify();
                }
            }
            "down" => {
                let max_idx = self.items.len().saturating_sub(1);
                if self.selected_idx < max_idx {
                    self.selected_idx += 1;
                    cx.notify();
                }
            }
            "delete" => {
                self.remove_at(self.selected_idx, cx);
            }
            "backspace" => {
                if self.query.pop().is_some() {
                    self.refresh_query(cx);
                    cx.notify();
                }
            }
            _ => {
                if let Some(ch) = event.keystroke.key_char.as_deref() {
                    if !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt {
                        self.query.push_str(ch);
                        self.refresh_query(cx);
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl Render for ClipboardWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preview_t = self.sync_size(window, cx);

        let bg = theme_color();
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

        let divider = div()
            .w_full()
            .h(px(CLIPBOARD_DIVIDER_HEIGHT))
            .flex_none()
            .bg(text_color_alpha(0x33));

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
                    let row_bg = if is_selected {
                        text_color_alpha(0x0f)
                    } else {
                        rgba(0x00000000)
                    };
                    let border_left = if is_selected {
                        text
                    } else {
                        rgba(0x00000000)
                    };

                    div()
                        .id(("clipboard-row", idx))
                        .flex_none()
                        .h(px(CLIPBOARD_ROW_HEIGHT))
                        .w_full()
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(row_bg)
                        .border_l_2()
                        .border_color(border_left)
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(text_color_alpha(0x0a)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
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
            .child(divider)
            .child(body);

        let show_preview = preview_t > 0.005 && self.last_image_path.is_some();
        let preview_w = (CLIPBOARD_PREVIEW_WIDTH * preview_t).round();
        let scroll_t = self.preview_scroll_anim.value();
        let scroll_dir = self.preview_scroll_dir;
        let panel_h = self.widget_height;

        let panel = div()
            .id("clipboard-panel")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .h(px(self.widget_height))
            .bg(bg)
            .flex()
            .flex_row()
            .overflow_hidden()
            .when(show_preview, |el| {
                let path = self.last_image_path.clone().unwrap();
                let prev_path = self.prev_image_path.clone();
                let scrolling = prev_path.is_some() && scroll_t < 0.999;

                let preview_content = div()
                    .relative()
                    .flex_none()
                    .w(px(CLIPBOARD_PREVIEW_WIDTH))
                    .h_full()
                    .overflow_hidden()
                    .when(scrolling, |inner| {
                        let old_path = prev_path.clone().unwrap();
                        inner
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(-scroll_dir * panel_h * scroll_t))
                                    .w(px(CLIPBOARD_PREVIEW_WIDTH))
                                    .h(px(panel_h))
                                    .p(px(CLIPBOARD_PADDING))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        img(old_path)
                                            .size_full()
                                            .object_fit(ObjectFit::Contain)
                                            .rounded(px(8.0)),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(scroll_dir * panel_h * (1.0 - scroll_t)))
                                    .w(px(CLIPBOARD_PREVIEW_WIDTH))
                                    .h(px(panel_h))
                                    .p(px(CLIPBOARD_PADDING))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        img(path.clone())
                                            .size_full()
                                            .object_fit(ObjectFit::Contain)
                                            .rounded(px(8.0)),
                                    ),
                            )
                    })
                    .when(!scrolling, |inner| {
                        inner.child(
                            div()
                                .w_full()
                                .h_full()
                                .p(px(CLIPBOARD_PADDING))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    img(path)
                                        .size_full()
                                        .object_fit(ObjectFit::Contain)
                                        .rounded(px(8.0)),
                                ),
                        )
                    });

                el.child(
                    div()
                        .flex_none()
                        .w(px(preview_w))
                        .h_full()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(preview_content),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(CLIPBOARD_DIVIDER_HEIGHT))
                        .h_full()
                        .bg(text_color_alpha(0x33)),
                )
            })
            .child(list_col);

        let panel = self.popup.corners.apply_bottom_rounding(panel);
        let panel = PopupLifecycle::attach_swipe_handlers(panel, cx, |w| &mut w.popup);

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
