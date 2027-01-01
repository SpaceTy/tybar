use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{App, AppContext};

use crate::bluetooth::BluetoothService;
use crate::config::Config;
use crate::ui::popup::PopupCorners;
use crate::window_options::{build_bluetooth_window_options, build_hardware_window_options};

pub fn spawn_hw_anim_test(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        let handle = cx
            .update(|cx| {
                let options = build_hardware_window_options(cx, Some(96.0), PopupCorners::Both);
                let stats = crate::ui::hardware_window::HardwareSnapshot {
                    cpu_pct: 42,
                    mem_pct: 58,
                    disk_pct: 37,
                    power_watts: "14W".to_string(),
                };
                let history = crate::ui::hardware_window::HardwareHistory::default();
                cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        crate::ui::hardware_window::HardwareWidget::new(
                            window,
                            cx,
                            stats,
                            history,
                            PopupCorners::Both,
                        )
                    })
                })
            })
            .await;
        if let Ok(handle) = handle {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            println!("[HW-ANIM] === START EXPAND ===");
            let _ = handle.update(cx, |widget, window, cx| {
                widget.toggle_cpu_graph(window, cx);
            });
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            println!("[HW-ANIM] === START COLLAPSE ===");
            let _ = handle.update(cx, |widget, window, cx| {
                widget.toggle_cpu_graph(window, cx);
            });
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            println!("[HW-ANIM] === START WINDOW CLOSE ===");
            let _ = handle.update(cx, |widget, window, cx| {
                widget.start_close(window, cx);
            });
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

pub fn spawn_bt_anim_test(
    cx: &mut App,
    bluetooth_service: Arc<Mutex<BluetoothService>>,
    config: Config,
) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
        let handle = cx
            .update(|cx| {
                let options = build_bluetooth_window_options(
                    &config,
                    cx,
                    Some(96.0),
                    PopupCorners::Both,
                    3,
                    config.window_width as f32,
                );
                cx.open_window(options, move |window, cx| {
                    let bt = bluetooth_service.clone();
                    cx.new(move |cx| {
                        crate::ui::window::BluetoothWidget::new(
                            window,
                            cx,
                            bt,
                            false,
                            true,
                            Vec::new(),
                            PopupCorners::Both,
                        )
                    })
                })
            })
            .await;
        if let Ok(handle) = handle {
            cx.background_executor()
                .timer(Duration::from_millis(700))
                .await;
            let _ = handle.update(cx, |widget, window, cx| {
                widget.start_close(window, cx);
            });
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}
