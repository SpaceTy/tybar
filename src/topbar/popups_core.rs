use std::sync::Arc;

use gpui::layer_shell::KeyboardInteractivity;
use gpui::{px, AppContext, Context, MouseDownEvent, Window, WindowKind};

use crate::ui::language_window::{language_widget_width, LanguageWidget};
use crate::ui::launcher_window::{LauncherStart, LauncherWidget};
use crate::ui::popup::{left_aligned_placement, right_aligned_placement, PopupCorners};
use crate::ui::wifi_window::WifiWidget;
use crate::ui::window::BluetoothWidget;

use super::TopBar;

impl TopBar {
    pub(super) fn toggle_bluetooth_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.bt_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("bluetooth", event, cx);
        let bluetooth_service = self.bluetooth_service.clone();
        let bt_enabled = self.config.enable_bluetooth_functionality;

        cx.spawn_in(window, async move |this, cx| {
            let service_for_bg = bluetooth_service.clone();
            let (powered, devices) = cx
                .background_executor()
                .spawn(async move {
                    service_for_bg
                        .lock()
                        .map(|service| (service.is_powered(), service.get_devices()))
                        .unwrap_or((false, Vec::new()))
                })
                .await;

            let open_task = this.update_in(cx, |this, window, cx| {
                if this.bt_window.is_some() {
                    return None;
                }
                let content_width = crate::bluetooth_widget_width(&devices, window);
                let (right_margin, corners) =
                    right_aligned_placement(pos.right_distance, content_width);
                let options = crate::build_bluetooth_window_options(
                    &this.config,
                    cx,
                    Some(right_margin),
                    corners,
                    devices.len(),
                    content_width,
                );
                let bluetooth_service = bluetooth_service.clone();
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        BluetoothWidget::new(
                            window,
                            cx,
                            bluetooth_service,
                            bt_enabled,
                            powered,
                            devices,
                            corners,
                        )
                    })
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| this.bt_window = Some(handle));
                }
            }
        })
        .detach();
    }

    pub(super) fn create_launcher(&mut self, hidden: bool, cx: &mut Context<Self>) {
        let initial_apps = self.launcher_apps.clone();
        let (mut options, _) = crate::build_launcher_window_options(cx, &initial_apps);
        let (start, ready) = if hidden {
            let WindowKind::LayerShell(layer) = &mut options.kind else { return };
            layer.keyboard_interactivity = KeyboardInteractivity::None;
            options.focus = false;
            let (send, receive) = futures::channel::oneshot::channel();
            (LauncherStart::Prewarm(send), Some(receive))
        } else {
            (LauncherStart::Cold, None)
        };
        self.launcher_pending_toggle = Some(false);
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| LauncherWidget::new(window, cx, initial_apps, start))
        });
        cx.spawn(async move |this, cx| {
            let mut handle = open_task.await.ok();
            if let Some(ready) = ready {
                if ready.await.is_err() {
                    handle = None;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.launcher_window = handle;
                if this.launcher_pending_toggle.take() == Some(true) {
                    this.toggle_launcher_widget(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn dismiss_visible_launcher(&self, cx: &mut Context<Self>) -> bool {
        self.launcher_window.is_some_and(|handle| {
            handle
                .update(cx, |widget, window, cx| {
                    if widget.is_hidden() {
                        return false;
                    }
                    widget.start_close(window, cx);
                    true
                })
                .unwrap_or(false)
        })
    }

    pub(super) fn toggle_launcher_widget(&mut self, cx: &mut Context<Self>) {
        if let Some(toggle) = &mut self.launcher_pending_toggle {
            *toggle = !*toggle;
            return;
        }
        if let Some(handle) = self.launcher_window {
            let apps = &self.launcher_apps;
            match handle.update(cx, |widget, window, cx| {
                if widget.is_open() {
                    widget.start_close(window, cx);
                    return true;
                }
                let (target_w, target_h) = crate::ui::launcher_window::launcher_target_window_size(
                    apps,
                    "",
                    0,
                    PopupCorners::Both,
                    window,
                    cx,
                );
                window.resize(gpui::size(px(target_w), px(target_h)));
                window.set_layer_popup_visible(true);
                window.replace_root(cx, |window, cx| {
                    LauncherWidget::new(window, cx, apps.clone(), LauncherStart::Reopen)
                });
                false
            }) {
                Ok(true) => return,
                Ok(false) => {}
                Err(_) => self.launcher_window = None,
            }
        }

        if self.launcher_window.is_none() {
            self.create_launcher(false, cx);
        }

        let refresh_task = cx.background_executor().spawn(async move {
            crate::launcher::load_applications()
                .into_iter()
                .map(Arc::new)
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let apps = refresh_task.await;
            let _ = this.update(cx, |this, cx| {
                this.launcher_apps = apps.clone();
                if let Some(handle) = &this.launcher_window {
                    let _ = handle.update(cx, |widget, _, cx| widget.set_results(apps, cx));
                }
            });
        })
        .detach();
    }

    pub(super) fn toggle_language_widget(
        &mut self,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.language_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }

        let (layouts, current_idx) = if !self.keyboard_layouts.is_empty() {
            (self.keyboard_layouts.clone(), self.keyboard_layout_idx)
        } else {
            match crate::language::read_keyboard_layouts() {
                Some(s) => (s.names, s.current_idx),
                None => (Vec::new(), 0),
            }
        };
        let pos = self.record_position("language", event, cx);
        let (left_margin, corners) =
            left_aligned_placement(pos.click_x, language_widget_width(layouts.len()));
        let blocked = crate::language::load_blocked_languages();
        let (options, widget_height) =
            crate::build_language_window_options(cx, left_margin, corners, layouts.len());

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| {
                LanguageWidget::new(
                    window,
                    cx,
                    layouts,
                    current_idx,
                    blocked,
                    widget_height,
                    corners,
                )
            })
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.language_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn toggle_wifi_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.wifi_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("network", event, cx);
        let wifi_service = self.wifi_service.clone();

        cx.spawn_in(window, async move |this, cx| {
            let (enabled, networks) = cx
                .background_executor()
                .spawn(async move {
                    let service = crate::wifi::WifiService::new();
                    (service.is_enabled(), service.get_networks())
                })
                .await;

            let open_task = this.update_in(cx, |this, window, cx| {
                if this.wifi_window.is_some() {
                    return None;
                }
                let content_width = crate::wifi_widget_width(&networks, window);
                let (left_margin, corners) = left_aligned_placement(pos.click_x, content_width);
                let options = crate::build_wifi_window_options(
                    &this.config,
                    cx,
                    left_margin,
                    corners,
                    networks.len(),
                    content_width,
                );
                let wifi_service = wifi_service.clone();
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        WifiWidget::new(window, cx, wifi_service, enabled, networks, corners)
                    })
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| this.wifi_window = Some(handle));
                }
            }
        })
        .detach();
    }
}
