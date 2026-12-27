use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, img, px, rgba, Context, FocusHandle, KeyDownEvent, MouseButton, MouseUpEvent, Render,
    Subscription, Window,
};

use crate::launcher::{launch_application, query_applications, AppEntry, DEFAULT_QUERY_LIMIT};
use crate::ui::popup::{PopupCorners, PopupLifecycle};

pub const LAUNCHER_PANEL_WIDTH: f32 = 520.0;
pub const LAUNCHER_PADDING: f32 = 16.0;
pub const LAUNCHER_SEARCH_HEIGHT: f32 = 40.0;
pub const LAUNCHER_GAP: f32 = 10.0;
pub const LAUNCHER_DIVIDER_HEIGHT: f32 = 1.0;
pub const LAUNCHER_ROW_HEIGHT: f32 = 44.0;
pub const LAUNCHER_EMPTY_HEIGHT: f32 = 56.0;
pub const LAUNCHER_MAX_VISIBLE_ROWS: usize = 8;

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
                    self.selected_idx = (self.selected_idx + 1).min(self.results.len() - 1);
                    cx.notify();
                }
            }
            "up" => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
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
        cx.notify();
    }
}

impl Render for LauncherWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible_count = self.results.len().min(LAUNCHER_MAX_VISIBLE_ROWS);
        let scroll_start = if self.selected_idx >= LAUNCHER_MAX_VISIBLE_ROWS {
            self.selected_idx + 1 - LAUNCHER_MAX_VISIBLE_ROWS
        } else {
            0
        };
        let visible_items: Vec<(usize, Arc<AppEntry>)> = self
            .results
            .iter()
            .enumerate()
            .skip(scroll_start)
            .take(visible_count)
            .map(|(i, a)| (i, Arc::clone(a)))
            .collect();

        let search_text = if self.query.is_empty() {
            "Search applications...".to_string()
        } else {
            self.query.clone()
        };
        let search_color = if self.query.is_empty() {
            crate::config::text_color_alpha(0x66)
        } else {
            crate::config::text_color()
        };

        let mut list = div().flex().flex_col().w_full().flex_1().overflow_hidden();

        if visible_items.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .h(px(LAUNCHER_EMPTY_HEIGHT))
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
                        .h(px(LAUNCHER_ROW_HEIGHT))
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
                                        .truncate()
                                        .child(app_name),
                                )
                                .when(!subtext.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(crate::config::text_color_alpha(0x99))
                                            .truncate()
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
                    .px(px(14.))
                    .flex()
                    .flex_row()
                    .items_center()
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
                                .mr(px(1.))
                                .when(self.cursor_visible, |c| c.bg(crate::config::text_color())),
                        )
                        .child(search_text.clone())
                    })
                    .when(!self.query.is_empty(), |el| {
                        el.child(search_text).child(
                            div()
                                .w(px(1.5))
                                .h(px(16.))
                                .ml(px(1.))
                                .when(self.cursor_visible, |c| c.bg(crate::config::text_color())),
                        )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .h(px(LAUNCHER_DIVIDER_HEIGHT))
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
