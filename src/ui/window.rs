use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{div, px, rgb, svg, ClickEvent, Context, Render, Subscription, Window};
use bluer::Address;

use crate::bluetooth::{BluetoothDevice, BluetoothService};
use crate::ui::device_row::{render_device_row, render_switch};
use crate::ui::popup::{
    format_elapsed, header_icon_button, refresh_button, PopupCorners, PopupLifecycle,
    ResizeAnimator,
};

pub const BLUETOOTH_PADDING: f32 = 8.0;
pub const BLUETOOTH_HEADER_ROW_HEIGHT: f32 = 36.0;
pub const BLUETOOTH_GAP: f32 = 4.0;
pub const BLUETOOTH_DIVIDER_HEIGHT: f32 = 1.0;
pub const BLUETOOTH_EMPTY_HEIGHT: f32 = 36.0;

pub struct BluetoothWidget {
    bluetooth_service: Arc<Mutex<BluetoothService>>,
    bluetooth_enabled: bool,
    powered: bool,
    devices: Vec<BluetoothDevice>,
    refreshing: bool,
    last_updated: Instant,
    last_elapsed_label: String,
    cached_target_size: Option<(f32, f32)>,
    resize_anim: ResizeAnimator,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl BluetoothWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        bluetooth_service: Arc<Mutex<BluetoothService>>,
        bluetooth_enabled: bool,
        powered: bool,
        devices: Vec<BluetoothDevice>,
        corners: PopupCorners,
    ) -> Self {
        let mut this = Self {
            bluetooth_service,
            bluetooth_enabled,
            powered,
            devices,
            refreshing: false,
            last_updated: Instant::now(),
            last_elapsed_label: "0".to_string(),
            cached_target_size: None,
            resize_anim: ResizeAnimator::default(),
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        // Only trigger redraws when the formatted elapsed label actually changes
        // (avoids 1Hz redraws once past 60s where the label is "1m", "2m", etc.).
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if this.popup.is_closing() {
                            return false;
                        }
                        if !this.refreshing {
                            let label = format_elapsed(this.last_updated);
                            if label != this.last_elapsed_label {
                                this.last_elapsed_label = label;
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        cx.notify();

        let refresh_start = Instant::now();
        let service = self.bluetooth_service.clone();
        let update_power = self.bluetooth_enabled;

        cx.spawn(async move |this, cx| {
            let (devices, actual_powered) = cx
                .background_executor()
                .spawn(async move {
                    let fetch_start = Instant::now();
                    let result = match service.lock() {
                        Ok(service) => (service.get_devices(), service.is_powered()),
                        Err(_) => (Vec::new(), false),
                    };
                    println!(
                        "[SPEED] Device fetching in background took: {:.2?}",
                        fetch_start.elapsed()
                    );
                    result
                })
                .await;

            let elapsed = refresh_start.elapsed();
            if elapsed < Duration::from_millis(600) {
                cx.background_executor()
                    .timer(Duration::from_millis(600) - elapsed)
                    .await;
            }

            let row_count = devices.len();
            let _ = this.update(cx, |this, cx| {
                if this.devices != devices {
                    this.devices = devices;
                    this.cached_target_size = None;
                }
                this.last_updated = Instant::now();
                this.last_elapsed_label = "0".to_string();
                if update_power {
                    this.powered = actual_powered;
                }
                this.refreshing = false;
                cx.notify();
            });
            println!(
                "[SPEED] UI update with {} devices took: {:.2?}",
                row_count,
                refresh_start.elapsed()
            );
        })
        .detach();
    }

    fn toggle_power(&mut self, cx: &mut Context<Self>) {
        let power = !self.powered;
        self.set_powered(power, cx);
    }

    fn set_powered(&mut self, power: bool, cx: &mut Context<Self>) {
        self.powered = power;
        cx.notify();

        if !self.bluetooth_enabled {
            return;
        }

        let service = self.bluetooth_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(service) => {
                            if power {
                                service.power_on()
                            } else {
                                service.power_off()
                            }
                        }
                        Err(_) => Err(anyhow::anyhow!("Bluetooth service lock poisoned")),
                    }
                })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to change Bluetooth power: {error:#}");
            }

            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();
    }

    fn set_device_connected(&mut self, address: Address, connect: bool, cx: &mut Context<Self>) {
        if let Some(device) = self.devices.iter_mut().find(|d| d.address == address) {
            device.connected = connect;
        }
        cx.notify();

        if !self.bluetooth_enabled {
            return;
        }

        let service = self.bluetooth_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(service) => {
                            if connect {
                                service.connect_device(address)
                            } else {
                                service.disconnect_device(address)
                            }
                        }
                        Err(_) => Err(anyhow::anyhow!("Bluetooth service lock poisoned")),
                    }
                })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to change device connection: {error:#}");
            }

            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();
    }

    fn pair_device(&mut self, address: Address, cx: &mut Context<Self>) {
        if !self.bluetooth_enabled {
            return;
        }

        let service = self.bluetooth_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(service) => service.pair_device(address),
                        Err(_) => Err(anyhow::anyhow!("Bluetooth service lock poisoned")),
                    }
                })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to pair device: {error:#}");
            }

            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_color = if self.powered {
            crate::config::text_color()
        } else {
            rgb(0x666666)
        };
        let test_mode = !self.bluetooth_enabled;

        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(BLUETOOTH_HEADER_ROW_HEIGHT))
            .gap(px(6.))
            .child(header_icon_button(
                "settings-button",
                "icons/settings.svg",
                16.0,
                |_: &ClickEvent, _window, _cx| {
                    let _ = std::process::Command::new("blueman-manager")
                        .spawn()
                        .or_else(|_| {
                            std::process::Command::new("gnome-control-center")
                                .arg("bluetooth")
                                .spawn()
                        });
                },
            ))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        svg()
                            .path("icons/bluetooth.svg")
                            .size(px(18.))
                            .flex_none()
                            .text_color(icon_color),
                    )
                    .child(
                        div()
                            .id("power-toggle")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.toggle_power(cx);
                            }))
                            .child(render_switch(self.powered)),
                    )
                    .when(test_mode, |element| {
                        element.child(div().text_xs().text_color(rgb(0xf39c12)).child("(Test)"))
                    }),
            )
            .child(div().flex_1())
            .child(refresh_button(
                "refresh-button",
                self.refreshing,
                self.last_updated,
                cx.listener(|this, _: &ClickEvent, _window, cx| {
                    println!("Refresh clicked");
                    this.refresh_devices(cx);
                }),
            ))
    }

    fn render_device_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .devices
            .iter()
            .map(|device| {
                let address = device.address;
                let connected = device.connected;
                render_device_row(
                    device,
                    cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_device_connected(address, !connected, cx);
                    }),
                    cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.pair_device(address, cx);
                    }),
                )
            })
            .collect::<Vec<_>>();

        div()
            .id("device-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .when(self.devices.is_empty(), |element| {
                element.child(
                    div()
                        .h(px(BLUETOOTH_EMPTY_HEIGHT))
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .text_color(crate::config::text_color_alpha(0xb3))
                        .child("No devices found"),
                )
            })
            .children(rows)
    }

}

impl Render for BluetoothWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.popup.is_closing() {
            let corners = self.popup.corners;
            let (target_w, target_h) = *self.cached_target_size.get_or_insert_with(|| {
                let w = crate::bluetooth_widget_width(&self.devices, window) + corners.extra_width();
                let h = crate::bluetooth_widget_height(self.devices.len(), 400.0);
                (w, h)
            });
            self.resize_anim.tick(target_w, target_h, window, cx);
        }

        let body = PopupLifecycle::attach_swipe_handlers(
            self.popup
                .corners
                .apply_bottom_rounding(
                    div()
                        .id("root")
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .gap(px(BLUETOOTH_GAP))
                        .p(px(BLUETOOTH_PADDING)),
                )
                .bg(crate::config::theme_color())
                .text_color(crate::config::text_color())
                .text_sm(),
            cx,
            |w| &mut w.popup,
        )
        .child(self.render_header(cx))
        .child(div().h(px(BLUETOOTH_DIVIDER_HEIGHT)).w_full().bg(crate::config::text_color_alpha(0x33)))
        .child(self.render_device_list(cx));

        self.popup.wrap_panel(
            "bluetooth-widget",
            window.viewport_size().height.as_f32(),
            body,
        )
    }
}
