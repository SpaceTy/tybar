use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, img, px, rgba, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseUpEvent,
    Render, Subscription, Window, WindowTextSystem,
};

use crate::launcher::{launch_application, query_applications, AppEntry, DEFAULT_QUERY_LIMIT};
use crate::ui::popup::{PopupCorners, PopupLifecycle, ResizeAnimator};

pub const LAUNCHER_PANEL_WIDTH: f32 = 520.0;
pub const LAUNCHER_MIN_WIDTH: f32 = 220.0;
pub const LAUNCHER_PADDING: f32 = 16.0;
pub const LAUNCHER_SEARCH_HEIGHT: f32 = 40.0;
pub const LAUNCHER_GAP: f32 = 10.0;
pub const LAUNCHER_DIVIDER_HEIGHT: f32 = 1.0;
pub const LAUNCHER_ROW_HEIGHT: f32 = 44.0;
pub const LAUNCHER_EMPTY_HEIGHT: f32 = 56.0;
pub const LAUNCHER_MAX_VISIBLE_ROWS: usize = 8;

const SEARCH_PLACEHOLDER: &str = "Search applications...";

pub fn launcher_visible_range(item_count: usize, selected_idx: usize) -> (usize, usize) {
    let visible_count = item_count.min(LAUNCHER_MAX_VISIBLE_ROWS);
    let scroll_start = if selected_idx >= LAUNCHER_MAX_VISIBLE_ROWS {
        (selected_idx + 1 - LAUNCHER_MAX_VISIBLE_ROWS)
            .min(item_count.saturating_sub(visible_count))
    } else {
        0
    };
    (scroll_start, visible_count)
}

pub fn launcher_widget_width_with_system(
    results: &[Arc<AppEntry>],
    query: &str,
    selected_idx: usize,
    text_system: &WindowTextSystem,
) -> f32 {
    // outer padding (32) + border (2) + search px (28) + cursor (2.5) + slack (3.5)
    const SEARCH_CHROME: f32 = LAUNCHER_PADDING * 2.0 + 36.0;
    // outer padding (32) + border_l_2 (2) + row px (24) + icon (24) + gap (10) + slack (4)
    const ROW_CHROME: f32 = LAUNCHER_PADDING * 2.0 + 64.0;

    let search_label = if query.is_empty() {
        SEARCH_PLACEHOLDER
    } else {
        query
    };
    let search_w = crate::measure_text_width_with_system(
        search_label,
        13.0,
        FontWeight::NORMAL,
        text_system,
    ) + SEARCH_CHROME;

    let (scroll_start, visible_count) = launcher_visible_range(results.len(), selected_idx);
    let max_row = results
        .iter()
        .skip(scroll_start)
        .take(visible_count)
        .map(|app| {
            let name_w = crate::measure_text_width_with_system(
                &app.name,
                13.0,
                FontWeight::NORMAL,
                text_system,
            );
            // Ignore the subtext (description): it truncates to fit the row.
            ROW_CHROME + name_w
        })
        .fold(LAUNCHER_MIN_WIDTH, f32::max);

    max_row
        .max(search_w)
        .clamp(LAUNCHER_MIN_WIDTH, LAUNCHER_PANEL_WIDTH)
        .ceil()
}

pub fn launcher_widget_width(
    results: &[Arc<AppEntry>],
    query: &str,
    selected_idx: usize,
    window: &Window,
) -> f32 {
    launcher_widget_width_with_system(results, query, selected_idx, window.text_system())
}

pub fn launcher_target_window_size(
    results: &[Arc<AppEntry>],
    query: &str,
    selected_idx: usize,
    corners: PopupCorners,
    window: &Window,
    cx: &gpui::App,
) -> (f32, f32) {
    let w = launcher_widget_width(results, query, selected_idx, window) + corners.extra_width();
    let h = launcher_widget_height(results.len(), crate::launcher_max_height(cx));
    (w, h)
}

pub fn launcher_widget_height(item_count: usize, max_height: f32) -> f32 {
    let visible = item_count.min(LAUNCHER_MAX_VISIBLE_ROWS);
    let list_height = if visible == 0 {
        LAUNCHER_EMPTY_HEIGHT
    } else {
        visible as f32 * LAUNCHER_ROW_HEIGHT
    };
    let base = LAUNCHER_PADDING * 2.0
        + LAUNCHER_SEARCH_HEIGHT
        + LAUNCHER_GAP
        + LAUNCHER_DIVIDER_HEIGHT
        + LAUNCHER_GAP;
    (base + list_height).min(max_height).round()
}

fn pop_word(s: &mut String) {
    while s.ends_with(char::is_whitespace) {
        s.pop();
    }
    while let Some(ch) = s.chars().last() {
        if ch.is_whitespace() {
            break;
        }
        s.pop();
    }
}

pub enum LauncherStart {
    Prewarm(futures::channel::oneshot::Sender<()>),
    Cold,
    Reopen,
}

pub struct LauncherWidget {
    results: Vec<Arc<AppEntry>>,
    query: String,
    query_seq: u64,
    selected_idx: usize,
    focus_handle: FocusHandle,
    cursor_visible: bool,
    last_typed: Instant,
    cached_target_size: Option<(f32, f32)>,
    resize_anim: ResizeAnimator,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl LauncherWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        results: Vec<Arc<AppEntry>>,
        start: LauncherStart,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let hidden = matches!(start, LauncherStart::Prewarm(_));
        if !hidden {
            window.focus(&focus_handle, cx);
        }

        let mut this = Self {
            results,
            query: String::new(),
            query_seq: 0,
            selected_idx: 0,
            focus_handle,
            cursor_visible: true,
            last_typed: Instant::now(),
            cached_target_size: None,
            resize_anim: ResizeAnimator::default(),
            popup: PopupLifecycle::new(window, PopupCorners::Both).retained(hidden),
            _subscriptions: Vec::new(),
        };

        match start {
            LauncherStart::Prewarm(ready) => {
                PopupLifecycle::prewarm(window, ready);
                return this;
            }
            LauncherStart::Cold => this.popup.prepare_open(window, cx, |w| &mut w.popup),
            LauncherStart::Reopen => {}
        }
        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        // Standard cursor blink: solid for 500ms after typing, then blink every 530ms.
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(530))
                .await;
            let keep_going = this
                .update_in(cx, |this, _, cx| {
                    if this.popup.is_closing() {
                        return false;
                    }
                    let next_visible = if this.last_typed.elapsed() >= Duration::from_millis(500) {
                        !this.cursor_visible
                    } else {
                        true
                    };
                    if next_visible != this.cursor_visible {
                        this.cursor_visible = next_visible;
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();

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

    fn update_query(&mut self, cx: &mut Context<Self>) {
        self.query_seq = self.query_seq.wrapping_add(1);
        let seq = self.query_seq;
        let query = self.query.clone();
        self.selected_idx = 0;
        self.last_typed = Instant::now();
        self.cursor_visible = true;
        self.cached_target_size = None;
        // Redraw immediately so typing feels instant while Elephant queries in the background.
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            query_applications(&query, DEFAULT_QUERY_LIMIT)
                .into_iter()
                .map(Arc::new)
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.query_seq == seq && this.is_open() {
                    this.results = results;
                    this.selected_idx = 0;
                    this.cached_target_size = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn launch_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(app) = self.results.get(self.selected_idx) {
            launch_application(app, &self.query);
            self.start_close(window, cx);
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => {
                self.start_close(window, cx);
            }
            "enter" => {
                self.launch_selected(window, cx);
            }
            "down" => {
                if !self.results.is_empty() {
                    let prev_scroll =
                        launcher_visible_range(self.results.len(), self.selected_idx).0;
                    self.selected_idx = (self.selected_idx + 1).min(self.results.len() - 1);
                    if launcher_visible_range(self.results.len(), self.selected_idx).0
                        != prev_scroll
                    {
                        self.cached_target_size = None;
                    }
                    cx.notify();
                }
            }
            "up" => {
                if self.selected_idx > 0 {
                    let prev_scroll =
                        launcher_visible_range(self.results.len(), self.selected_idx).0;
                    self.selected_idx -= 1;
                    if launcher_visible_range(self.results.len(), self.selected_idx).0
                        != prev_scroll
                    {
                        self.cached_target_size = None;
                    }
                    cx.notify();
                }
            }
            "backspace" => {
                if event.keystroke.modifiers.control {
                    pop_word(&mut self.query);
                } else {
                    self.query.pop();
                }
                self.update_query(cx);
            }
            "delete" => {
                if event.keystroke.modifiers.control {
                    pop_word(&mut self.query);
                    self.update_query(cx);
                }
            }
            _ => {
                if !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform
                {
                    if let Some(ch) = &event.keystroke.key_char {
                        self.query.push_str(ch);
                        self.update_query(cx);
                    } else if key.len() == 1 {
                        self.query.push_str(key);
                        self.update_query(cx);
                    }
                }
            }
        }
    }

    pub fn set_results(&mut self, results: Vec<Arc<AppEntry>>, cx: &mut Context<Self>) {
        if !self.query.is_empty() || self.popup.is_closing() {
            return;
        }
        self.results = results;
        if self.selected_idx >= self.results.len() {
            self.selected_idx = self.results.len().saturating_sub(1);
        }
        self.cached_target_size = None;
        cx.notify();
    }
}

impl Render for LauncherWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.popup.is_closing() {
            let corners = self.popup.corners;
            let (target_w, target_h) = *self.cached_target_size.get_or_insert_with(|| {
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

        let search_text = if self.query.is_empty() {
            SEARCH_PLACEHOLDER.to_string()
        } else {
            self.query.clone()
        };
        let search_color = if self.query.is_empty() {
            crate::config::text_color_alpha(0x66)
        } else {
            crate::config::text_color()
        };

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
                let bg = if is_selected {
                    crate::config::text_color_alpha(0x0f)
                } else {
                    rgba(0x00000000)
                };
                let border_left = if is_selected {
                    crate::config::text_color()
                } else {
                    rgba(0x00000000)
                };
                let app_to_launch = Arc::clone(&app);
                let query_for_launch = self.query.clone();
                let subtext = app.subtext.clone();
                let icon_path = app.icon_path.clone();
                let app_name = app.name.clone();

                list = list.child(
                    div()
                        .id(("launcher-row", idx))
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
                        .bg(bg)
                        .border_l_2()
                        .border_color(border_left)
                        .cursor_pointer()
                        .hover(|s| s.bg(crate::config::text_color_alpha(0x0a)))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                                if this.popup.is_tap(event.position.y.as_f32(), 8.0) {
                                    launch_application(&app_to_launch, &query_for_launch);
                                    this.popup.cancel_swipe();
                                    this.popup.set_mouse_down(false);
                                    this.start_close(window, cx);
                                }
                            }),
                        )
                        .child(
                            div()
                                .w(px(24.))
                                .h(px(24.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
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

        let panel = PopupLifecycle::attach_swipe_handlers(
            self.popup
                .corners
                .apply_bottom_rounding(
                    div()
                        .id("launcher-panel")
                        .track_focus(&self.focus_handle)
                        .w_full()
                        .min_w_0()
                        .h_full()
                        .p(px(LAUNCHER_PADDING))
                        .flex()
                        .flex_col()
                        .gap(px(LAUNCHER_GAP)),
                )
                .bg(crate::config::theme_color())
                .text_color(crate::config::text_color())
                .on_key_down(cx.listener(Self::handle_key_down)),
            cx,
            |w| &mut w.popup,
        )
            .child(
                div()
                    .w_full()
                    .h(px(LAUNCHER_SEARCH_HEIGHT))
                    .flex_none()
                    .px(px(14.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(crate::config::text_color_alpha(0x08))
                    .border_1()
                    .border_color(crate::config::text_color_alpha(0x0f))
                    .text_size(px(13.))
                    .text_color(search_color)
                    .when(self.query.is_empty(), |el| {
                        el.child(
                            div()
                                .w(px(1.5))
                                .h(px(16.))
                                .flex_none()
                                .mr(px(1.))
                                .when(self.cursor_visible, |c| c.bg(crate::config::text_color())),
                        )
                        .child(div().min_w_0().truncate().child(search_text.clone()))
                    })
                    .when(!self.query.is_empty(), |el| {
                        el.child(div().min_w_0().truncate().child(search_text))
                            .child(
                                div()
                                    .w(px(1.5))
                                    .h(px(16.))
                                    .flex_none()
                                    .ml(px(1.))
                                    .when(self.cursor_visible, |c| {
                                        c.bg(crate::config::text_color())
                                    }),
                            )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .h(px(LAUNCHER_DIVIDER_HEIGHT))
                    .flex_none()
                    .bg(crate::config::text_color_alpha(0x33)),
            )
            .child(list);

        self.popup.wrap_panel(
            "launcher-widget",
            window.viewport_size().height.as_f32(),
            panel,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_height_fits_content_and_clamps_to_max() {
        let base = LAUNCHER_PADDING * 2.0
            + LAUNCHER_SEARCH_HEIGHT
            + LAUNCHER_GAP
            + LAUNCHER_DIVIDER_HEIGHT
            + LAUNCHER_GAP;
        assert_eq!(launcher_widget_height(0, 800.0), base + LAUNCHER_EMPTY_HEIGHT);
        assert_eq!(launcher_widget_height(1, 800.0), base + LAUNCHER_ROW_HEIGHT);
        assert_eq!(
            launcher_widget_height(4, 800.0),
            base + 4.0 * LAUNCHER_ROW_HEIGHT
        );
        assert_eq!(
            launcher_widget_height(LAUNCHER_MAX_VISIBLE_ROWS, 800.0),
            base + LAUNCHER_MAX_VISIBLE_ROWS as f32 * LAUNCHER_ROW_HEIGHT
        );
        assert_eq!(
            launcher_widget_height(20, 800.0),
            base + LAUNCHER_MAX_VISIBLE_ROWS as f32 * LAUNCHER_ROW_HEIGHT
        );
        assert_eq!(launcher_widget_height(20, 300.0), 300.0);
    }

    #[test]
    fn launcher_visible_range_tracks_scroll_window() {
        assert_eq!(launcher_visible_range(0, 0), (0, 0));
        assert_eq!(launcher_visible_range(5, 0), (0, 5));
        assert_eq!(launcher_visible_range(5, 4), (0, 5));
        assert_eq!(launcher_visible_range(12, 0), (0, 8));
        assert_eq!(launcher_visible_range(12, 7), (0, 8));
        assert_eq!(launcher_visible_range(12, 8), (1, 8));
        assert_eq!(launcher_visible_range(12, 11), (4, 8));
        assert_eq!(launcher_visible_range(12, 99), (4, 8));
    }
}
