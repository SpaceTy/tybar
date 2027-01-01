use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Context, Render, Subscription, Window};

use super::animation::WIDGET_CLOSE_DURATION;
use super::swipe::{get_swipe_state, SwipeState};
use super::window::PopupCorners;

/// Lightweight trait implemented by every popup widget to unlock zero-boilerplate
/// activation tracking, panel body styling, swipe-up handlers, and closing.
pub trait PopupWidget: Sized + Render + 'static {
    fn popup_mut(&mut self) -> &mut PopupLifecycle;
}

/// Shared lifecycle, auto-close on unfocus, close animation, and swipe-up controller.
pub struct PopupLifecycle {
    pub corners: PopupCorners,
    pub(super) mouse_down: bool,
    pub(super) swipe_start_y: Option<f32>,
    pub(super) swipe_ignore: bool,
    was_active: bool,
    close_on_unfocus: bool,
    pub(super) close_started: Option<Instant>,
    pub(super) preparing: bool,
    hidden: Option<Rc<Cell<bool>>>,
}

impl PopupLifecycle {
    pub fn new(window: &Window, corners: PopupCorners) -> Self {
        Self {
            corners,
            mouse_down: false,
            swipe_start_y: None,
            swipe_ignore: false,
            was_active: window.is_window_active(),
            close_on_unfocus: true,
            close_started: None,
            preparing: false,
            hidden: None,
        }
    }

    pub fn prepare_open<V: 'static>(
        &mut self,
        window: &Window,
        cx: &Context<V>,
        popup: fn(&mut V) -> &mut Self,
    ) {
        if !matches!(get_swipe_state(), SwipeState::Idle) {
            return;
        }
        self.preparing = true;
        let view = cx.weak_entity();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        let state = popup(view);
                        state.preparing = false;
                        if !state.is_closing() {
                            cx.notify();
                        }
                    });
                });
            });
        });
    }

    pub fn prepare<V: PopupWidget>(&mut self, window: &Window, cx: &Context<V>) {
        self.prepare_open(window, cx, V::popup_mut);
    }

    pub fn prewarm(window: &Window, ready: futures::channel::oneshot::Sender<()>) {
        window.set_input_region(Some(&[]));
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, _| {
                    if window.set_layer_popup_visible(false) {
                        let _ = ready.send(());
                    } else {
                        window.remove_window();
                    }
                });
            });
        });
    }

    pub fn retained(mut self, hidden: bool) -> Self {
        self.hidden = Some(Rc::new(Cell::new(hidden)));
        self
    }

    pub fn with_close_on_unfocus(mut self, close_on_unfocus: bool) -> Self {
        self.close_on_unfocus = close_on_unfocus;
        self
    }

    pub fn set_close_on_unfocus(&mut self, value: bool) {
        self.close_on_unfocus = value;
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden.as_ref().is_some_and(|hidden| hidden.get())
    }

    pub fn is_closing(&self) -> bool {
        self.close_started.is_some() || self.is_hidden()
    }

    pub fn ignore_swipe(&mut self) {
        self.swipe_ignore = true;
    }

    pub fn cancel_swipe(&mut self) {
        self.swipe_start_y = None;
    }

    pub fn set_mouse_down(&mut self, down: bool) {
        self.mouse_down = down;
    }

    pub fn is_tap(&self, end_y: f32, threshold_px: f32) -> bool {
        self.swipe_start_y
            .map(|start_y| (start_y - end_y).abs() < threshold_px)
            .unwrap_or(false)
    }

    pub fn observe<T: PopupWidget>(window: &mut Window, cx: &mut Context<T>) -> Subscription {
        Self::observe_activation(window, cx, T::popup_mut)
    }

    pub fn observe_activation<T: 'static + Render>(
        window: &mut Window,
        cx: &mut Context<T>,
        get_popup: fn(&mut T) -> &mut PopupLifecycle,
    ) -> Subscription {
        cx.observe_window_activation(window, move |this, window, cx| {
            let popup = get_popup(this);
            if window.is_window_active() {
                popup.was_active = true;
                return;
            }
            if !popup.was_active || !popup.close_on_unfocus {
                return;
            }
            if cx.has_active_or_platform_drag() {
                cx.spawn_in(window, async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let stop = this
                        .update_in(cx, |this, window, cx| {
                            if window.is_window_active() {
                                return true;
                            }
                            if cx.has_active_or_platform_drag() {
                                return false;
                            }
                            get_popup(this).start_close(window, cx);
                            true
                        })
                        .unwrap_or(true);
                    if stop {
                        break;
                    }
                })
                .detach();
                return;
            }
            if !popup.mouse_down {
                popup.start_close(window, cx);
                return;
            }
            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..10 {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let stop = this
                        .update_in(cx, |this, window, cx| {
                            let popup = get_popup(this);
                            if window.is_window_active() {
                                return true;
                            }
                            if !popup.mouse_down {
                                popup.start_close(window, cx);
                                return true;
                            }
                            false
                        })
                        .unwrap_or(true);
                    if stop {
                        break;
                    }
                }
            })
            .detach();
        })
    }

    pub fn start_close<T: 'static + Render>(&mut self, window: &mut Window, cx: &mut Context<T>) {
        if self.is_closing() {
            return;
        }
        self.close_started = Some(Instant::now());
        let hidden = self.hidden.clone();
        let finish = move |window: &mut Window, cx: &mut Context<T>| {
            if let Some(hidden) = hidden {
                if window.set_layer_popup_visible(false) {
                    hidden.set(true);
                    cx.notify();
                    return;
                }
            }
            window.remove_window();
        };
        if self.preparing {
            finish(window, cx);
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(WIDGET_CLOSE_DURATION).await;
            let _ = view.update_in(cx, |_, window, cx| {
                if window
                    .root::<T>()
                    .flatten()
                    .is_some_and(|root| root.entity_id() == cx.entity_id())
                {
                    finish(window, cx);
                }
            });
        })
        .detach();
    }
}
