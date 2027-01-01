use std::collections::HashSet;

use gpui::{px, AppContext, Context, MouseDownEvent, Window};

use crate::ui::clipboard_window::{
    clipboard_widget_height, ClipboardStart, ClipboardWidget, CLIPBOARD_DIVIDER_HEIGHT,
    CLIPBOARD_PREVIEW_WIDTH, CLIPBOARD_WIDTH,
};
use crate::ui::popup::{
    build_popup_window_options, display_max_height, right_aligned_placement, PopupWindowSpec,
};
use crate::ui::quickfiles::{Listing, Quickfiles};
use crate::ui::recording_window::{
    recording_widget_height, RecordingWidget, RECORDING_WIDGET_WIDTH,
};

use super::{PopupKind, TopBar};

impl TopBar {
    fn resolve_right_distance(
        &mut self,
        name: &str,
        kind: PopupKind,
        event: Option<&MouseDownEvent>,
        cx: &mut Context<Self>,
    ) -> f32 {
        if let Some(ev) = event {
            return self.record_position(name, ev, cx).right_distance;
        }
        self.pill_bounds
            .lock()
            .ok()
            .and_then(|map| map.get(&kind).copied())
            .map(|b| (self.bar_width - f32::from(b.right())).max(0.0))
            .unwrap_or(24.0)
    }

    pub(super) fn toggle_quickfiles(
        &mut self,
        event: &MouseDownEvent,
        browse: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.quickfiles_window.take() {
            if handle
                .update(cx, |w, window, cx| {
                    w.start_close(window, cx);
                    w.browse == browse
                })
                .unwrap_or(false)
            {
                return;
            }
        }
        let new_downloads = if browse {
            HashSet::new()
        } else {
            self.take_new_downloads()
        };
        let pos = self.record_position("quickfiles", event, cx);
        let config = self.config.quickfiles.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut listing = cx
                .background_executor()
                .spawn(async move { Listing::initial(config, browse) })
                .await;
            let open = this.update_in(cx, |this, window, cx| {
                if this.quickfiles_window.is_some() {
                    return None;
                }
                let (options, corners) = listing.options(pos.right_distance, window, cx);
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(|cx| {
                        Quickfiles::new(listing, corners, new_downloads, None, false, window, cx)
                    })
                }))
            });
            if let Ok(Some(open)) = open {
                if let Ok(handle) = open.await {
                    let _ = this.update(cx, |this, _| this.quickfiles_window = Some(handle));
                }
            }
        })
        .detach();
    }

    pub(super) fn create_clipboard(
        &mut self,
        hidden: bool,
        right_distance: f32,
        cx: &mut Context<Self>,
    ) {
        let initial_items = self.clipboard_items.clone();
        let max_height = display_max_height(cx, 64.0, 200.0, 1016.0);
        let (right_margin, corners) = right_aligned_placement(right_distance, CLIPBOARD_WIDTH);
        let widget_height = clipboard_widget_height(initial_items.len(), max_height);
        let options = build_popup_window_options(
            cx,
            PopupWindowSpec::right(
                "tybar-clipboard",
                "tybar-clipboard",
                CLIPBOARD_WIDTH + CLIPBOARD_PREVIEW_WIDTH + CLIPBOARD_DIVIDER_HEIGHT,
                widget_height,
                corners,
                right_margin,
            ),
        );
        let (ready_tx, ready_rx) = futures::channel::oneshot::channel();
        self.clipboard_pending_toggle = Some(false);
        let open_task = cx.open_window(options, move |window, cx| {
            let start = if hidden {
                ClipboardStart::Prewarm(ready_tx)
            } else {
                drop(ready_tx);
                ClipboardStart::Cold
            };
            cx.new(move |cx| {
                ClipboardWidget::new(
                    window,
                    cx,
                    initial_items,
                    CLIPBOARD_WIDTH,
                    max_height,
                    corners,
                    start,
                )
            })
        });
        cx.spawn(async move |this, cx| {
            let handle = open_task.await.ok();
            if hidden && handle.is_some() {
                let _ = ready_rx.await;
            }
            let _ = this.update(cx, |this, cx| {
                this.clipboard_window = handle;
                if this.clipboard_pending_toggle.take() == Some(true) {
                    this.toggle_clipboard_widget_at(None, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn toggle_recording_widget(
        &mut self,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.toggle_recording_widget_at(Some(event), cx);
    }

    pub(super) fn toggle_recording_widget_at(
        &mut self,
        event: Option<&MouseDownEvent>,
        cx: &mut Context<Self>,
    ) {
        if let Some(toggle) = &mut self.recording_pending_toggle {
            *toggle = !*toggle;
            return;
        }
        if let Some(handle) = self.recording_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    if widget.is_open() {
                        widget.start_close(window, cx);
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false)
            {
                return;
            }
        }

        let right_distance = self.resolve_right_distance("recording", PopupKind::Recording, event, cx);

        let max_height = display_max_height(cx, 64.0, 200.0, 1016.0);
        let is_rec = crate::recorder::is_recording();
        let has_last = crate::recorder::last_recording_path().is_some();
        let widget_height = recording_widget_height(is_rec, false, has_last, max_height);
        let (right_margin, corners) =
            right_aligned_placement(right_distance, RECORDING_WIDGET_WIDTH);
        let options = build_popup_window_options(
            cx,
            PopupWindowSpec::right(
                "tybar-recording",
                "tybar-recording",
                RECORDING_WIDGET_WIDTH,
                widget_height,
                corners,
                right_margin,
            ),
        );
        self.recording_pending_toggle = Some(false);
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                RecordingWidget::new(window, cx, Vec::new(), widget_height, max_height, corners)
            })
        });
        cx.spawn(async move |this, cx| {
            let handle = open_task.await.ok();
            let _ = this.update(cx, |this, cx| {
                this.recording_window = handle;
                let pending = this.recording_pending_toggle.take();
                if handle.is_some() && pending == Some(true) {
                    this.toggle_recording_widget_at(None, cx);
                }
            });
            let Some(handle) = handle else { return };
            let monitors = cx
                .background_executor()
                .spawn(async move { crate::recorder::list_monitors() })
                .await;
            let _ = handle.update(cx, |w, _, cx| w.set_monitors(monitors, cx));
        })
        .detach();
    }

    pub(super) fn toggle_clipboard_widget(
        &mut self,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.toggle_clipboard_widget_at(Some(event), cx);
    }

    pub(super) fn toggle_clipboard_widget_at(
        &mut self,
        event: Option<&MouseDownEvent>,
        cx: &mut Context<Self>,
    ) {
        if let Some(toggle) = &mut self.clipboard_pending_toggle {
            *toggle = !*toggle;
            return;
        }
        let right_distance = self.resolve_right_distance("clipboard", PopupKind::Clipboard, event, cx);

        let max_height = display_max_height(cx, 64.0, 200.0, 1016.0);
        let (_, corners) = right_aligned_placement(right_distance, CLIPBOARD_WIDTH);

        if let Some(handle) = self.clipboard_window {
            let items = self.clipboard_items.clone();
            match handle.update(cx, |widget, window, cx| {
                if widget.is_open() {
                    widget.start_close(window, cx);
                    return true;
                }
                let target_w = CLIPBOARD_WIDTH
                    + CLIPBOARD_PREVIEW_WIDTH
                    + CLIPBOARD_DIVIDER_HEIGHT
                    + corners.extra_width();
                let target_h = clipboard_widget_height(items.len(), max_height);
                window.resize(gpui::size(px(target_w), px(target_h)));
                window.set_layer_popup_visible(true);
                window.replace_root(cx, |window, cx| {
                    ClipboardWidget::new(
                        window,
                        cx,
                        items,
                        CLIPBOARD_WIDTH,
                        max_height,
                        corners,
                        ClipboardStart::Reopen,
                    )
                });
                false
            }) {
                Ok(true) => return,
                Ok(false) => {
                    let handle_copy = handle;
                    cx.spawn(async move |this, cx| {
                        let fresh = cx
                            .background_executor()
                            .spawn(async move {
                                crate::clipboard::query_clipboard(
                                    "",
                                    crate::clipboard::DEFAULT_CLIPBOARD_LIMIT,
                                )
                            })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.clipboard_items = fresh.clone();
                            let _ = handle_copy.update(cx, |w, _, cx| w.set_items(fresh, cx));
                        });
                    })
                    .detach();
                    return;
                }
                Err(_) => self.clipboard_window = None,
            }
        }

        if self.clipboard_window.is_none() {
            self.create_clipboard(false, right_distance, cx);
        }
    }
}
