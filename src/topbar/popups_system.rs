use std::sync::Arc;

use gpui::{AppContext, Context, MouseDownEvent, Window};

use crate::tray::TrayMenu;
use crate::ui::battery_window::{BatteryWidget, BATTERY_WIDGET_WIDTH};
use crate::ui::hardware_window::{HardwareWidget, HARDWARE_WIDGET_WIDTH};
use crate::ui::popup::right_aligned_placement;
use crate::ui::theme_window::{ThemeWindow, THEME_WIDTH};
use crate::ui::tray_menu::{build_tray_menu_window_options, TrayMenuPopup};

use super::TopBar;

impl TopBar {
    pub(super) fn toggle_theme_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.theme_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("theme", event, cx);
        let (right_margin, corners) = right_aligned_placement(pos.right_distance, THEME_WIDTH);
        cx.spawn_in(window, async move |this, cx| {
            let open_task = this.update_in(cx, |this, _, cx| {
                if this.theme_window.is_some() {
                    return None;
                }
                let options = crate::build_theme_window_options(cx, Some(right_margin), corners);
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| ThemeWindow::new(corners, window, cx))
                }))
            });
            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| this.theme_window = Some(handle));
                }
            }
        })
        .detach();
    }

    pub(super) fn toggle_battery_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.battery_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("battery", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, BATTERY_WIDGET_WIDTH);
        let (pct, charging, plugged) = (
            self.state.battery_pct,
            self.state.battery_charging,
            self.state.battery_plugged,
        );
        cx.spawn_in(window, async move |this, cx| {
            let samples = cx
                .background_executor()
                .spawn(async move { Arc::new(crate::battery::load_last_24h()) })
                .await;
            let open_task = this.update_in(cx, |this, _, cx| {
                if this.battery_window.is_some() {
                    return None;
                }
                let options = crate::build_battery_window_options(cx, Some(right_margin), corners);
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        BatteryWidget::new(window, cx, samples, pct, charging, plugged, corners)
                    })
                }))
            });
            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| this.battery_window = Some(handle));
                }
            }
        })
        .detach();
    }

    pub(super) fn toggle_hardware_widget(
        &mut self,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.hw_window.take() {
            if handle
                .update(cx, |widget, window, cx| widget.start_close(window, cx))
                .is_ok()
            {
                return;
            }
        }
        let pos = self.record_position("hardware", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, HARDWARE_WIDGET_WIDTH);
        let options = crate::build_hardware_window_options(cx, Some(right_margin), corners);
        let snapshot = self.hardware_snapshot();
        let history = self.hardware_history.clone();
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| HardwareWidget::new(window, cx, snapshot, history, corners))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.hw_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn open_tray_menu(&mut self, menu: TrayMenu, bar_width: f32, cx: &mut Context<Self>) {
        if let Some(handle) = self.tray_menu_window.take() {
            let mut same_menu = false;
            let _ = handle.update(cx, |popup, window, cx| {
                same_menu = popup.menu.key == menu.key;
                popup.start_close(window, cx);
            });
            if same_menu {
                return;
            }
        }
        let Some(tray_service) = self.tray_service.clone() else {
            return;
        };
        let (options, corners, max_height) = build_tray_menu_window_options(cx, &menu, bar_width);
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TrayMenuPopup::new(window, cx, menu, tray_service, corners, max_height))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| this.tray_menu_window = Some(handle));
            }
        })
        .detach();
    }
}
