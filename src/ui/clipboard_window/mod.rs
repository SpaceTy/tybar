mod preview;
mod render;

use std::path::PathBuf;

use preview::image_preview_path;

use gpui::{Context, FocusHandle, Focusable, KeyDownEvent, Subscription, Window};

use crate::clipboard::{
    copy_entry, query_clipboard, remove_entry, ClipboardEntry, DEFAULT_CLIPBOARD_LIMIT,
};
use crate::ui::popup::{
    PopupCorners, PopupLifecycle, PopupWidget, ProgressAnimator, ResizeAnimator,
};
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

pub enum ClipboardStart {
    Prewarm(futures::channel::oneshot::Sender<()>),
    Cold,
    Reopen,
}

pub struct ClipboardWidget {
    pub(super) query: String,
    pub(super) items: Vec<ClipboardEntry>,
    pub(super) selected_idx: usize,
    pub(super) focus_handle: FocusHandle,
    pub(super) widget_width: f32,
    pub(super) widget_height: f32,
    max_height: f32,
    resize: ResizeAnimator,
    preview_anim: ProgressAnimator,
    preview_target: f32,
    pub(super) preview_scroll_anim: ProgressAnimator,
    pub(super) preview_scroll_dir: f32,
    pub(super) prev_image_path: Option<PathBuf>,
    pub(super) last_image_path: Option<PathBuf>,
    last_selected_idx: usize,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for ClipboardWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl Focusable for ClipboardWidget {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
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

        let mut this = Self {
            query: String::new(),
            items,
            selected_idx: 0,
            focus_handle,
            widget_width,
            widget_height,
            max_height,
            resize: ResizeAnimator::default(),
            preview_anim: ProgressAnimator::new(preview_target),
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
            ClipboardStart::Cold => this.popup.prepare(window, cx),
            ClipboardStart::Reopen => {}
        }

        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));
        this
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

    pub(super) fn sync_size(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let current_img = self.items.get(self.selected_idx).and_then(image_preview_path);
        if let Some(ref new_path) = current_img {
            if self.last_image_path.as_ref() != Some(new_path) {
                if let Some(old_path) = self.last_image_path.take() {
                    self.prev_image_path = Some(old_path);
                    self.preview_scroll_dir =
                        if self.selected_idx >= self.last_selected_idx { 1.0 } else { -1.0 };
                    self.preview_scroll_anim = ProgressAnimator::new(0.0);
                    self.preview_scroll_anim
                        .animate_to(1.0, WIDGET_OPEN_DURATION, true, window, cx);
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
            let dur = if opening { WIDGET_OPEN_DURATION } else { WIDGET_CLOSE_DURATION };
            self.preview_anim.animate_to(target_progress, dur, opening, window, cx);
        }
        let _ = self.preview_anim.tick(window, cx);
        if !self.popup.is_closing() {
            let target_h = clipboard_widget_height(self.items.len(), self.max_height);
            self.widget_height = target_h;
            let full_w = self.widget_width
                + CLIPBOARD_PREVIEW_WIDTH
                + CLIPBOARD_DIVIDER_HEIGHT
                + self.popup.corners.extra_width();
            self.resize.tick(full_w, target_h, window, cx);
        }
        self.preview_anim.value()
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

    pub(super) fn activate_selected(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.start_close(window, cx),
            "enter" => self.activate_selected(self.selected_idx, window, cx),
            "up" if self.selected_idx > 0 => {
                self.selected_idx -= 1;
                cx.notify();
            }
            "down" if self.selected_idx < self.items.len().saturating_sub(1) => {
                self.selected_idx += 1;
                cx.notify();
            }
            "delete" => self.remove_at(self.selected_idx, cx),
            "backspace" if self.query.pop().is_some() => {
                self.refresh_query(cx);
                cx.notify();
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
