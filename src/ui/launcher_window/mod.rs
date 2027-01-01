mod actions;
mod chrome;
mod render;
pub mod sizing;

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, FocusHandle, Subscription, Window};

use crate::launcher::AppEntry;
use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, ResizeAnimator};

pub use sizing::{
    launcher_target_window_size, launcher_widget_height, launcher_widget_width_with_system,
    picker_width, LAUNCHER_PANEL_WIDTH,
};

pub enum LauncherStart {
    Prewarm(futures::channel::oneshot::Sender<()>),
    Cold,
    Choose {
        reply: tokio::sync::oneshot::Sender<String>,
        title: &'static str,
        consent: bool,
        multiple: bool,
        screencast: bool,
        corners: PopupCorners,
    },
    Reopen,
}

#[derive(Default)]
pub(super) struct CastPreview {
    pub label: Option<String>,
    pub frame: Option<Arc<gpui::RenderImage>>,
    pub task: Option<gpui::Task<()>>,
    pub failed: bool,
}

pub(super) struct AppChoice {
    pub preview: Option<CastPreview>,
    pub title: &'static str,
    pub consent: bool,
    pub checked: Option<Vec<String>>,
    pub apps: Vec<Arc<AppEntry>>,
    pub reply: Option<tokio::sync::oneshot::Sender<String>>,
}

pub struct LauncherWidget {
    pub(super) choice: Option<AppChoice>,
    pub(super) results: Vec<Arc<AppEntry>>,
    pub(super) query: String,
    pub(super) query_seq: u64,
    pub(super) selected_idx: usize,
    pub(super) focus_handle: FocusHandle,
    pub(super) cursor_visible: bool,
    pub(super) last_typed: Instant,
    pub(super) cached_target_size: Option<(f32, f32)>,
    pub(super) resize_anim: ResizeAnimator,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for LauncherWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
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

        let popup = if let LauncherStart::Choose { corners, .. } = &start {
            PopupLifecycle::new(window, *corners)
        } else {
            PopupLifecycle::new(window, PopupCorners::Both).retained(hidden)
        };

        let mut this = Self {
            choice: None,
            results,
            query: String::new(),
            query_seq: 0,
            selected_idx: 0,
            focus_handle,
            cursor_visible: true,
            last_typed: Instant::now(),
            cached_target_size: None,
            resize_anim: ResizeAnimator::default(),
            popup,
            _subscriptions: Vec::new(),
        };

        match start {
            LauncherStart::Prewarm(ready) => {
                PopupLifecycle::prewarm(window, ready);
                return this;
            }
            LauncherStart::Choose {
                reply,
                title,
                consent,
                multiple,
                screencast,
                ..
            } => {
                this.choice = Some(AppChoice {
                    title,
                    consent,
                    preview: screencast.then(CastPreview::default),
                    checked: multiple.then(Vec::new),
                    apps: this.results.clone(),
                    reply: Some(reply),
                });
                this.popup.prepare(window, cx);
            }
            LauncherStart::Cold => this.popup.prepare(window, cx),
            LauncherStart::Reopen => {}
        }

        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));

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

    pub fn replace_choices(&mut self, apps: Vec<Arc<AppEntry>>, cx: &mut Context<Self>) {
        if let Some(choice) = &mut self.choice {
            choice.apps = apps;
            self.update_query(cx);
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
