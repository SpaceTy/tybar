mod actions;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{div, px, svg, ClickEvent, Context, FontWeight, Render, Subscription, Window};

use crate::bluetooth::{BluetoothDevice, BluetoothService};
use crate::ui::device_row::{render_device_row, render_switch, DEVICE_ROW_HEIGHT};
use crate::ui::popup::{
    format_elapsed, header_icon_button, horizontal_divider, measure_text_width, refresh_button,
    DynamicSize, PopupCorners, PopupLifecycle, PopupWidget,
};

pub const BLUETOOTH_PADDING: f32 = 8.0;
pub const BLUETOOTH_HEADER_ROW_HEIGHT: f32 = 36.0;
pub const BLUETOOTH_GAP: f32 = 4.0;
pub const BLUETOOTH_DIVIDER_HEIGHT: f32 = 1.0;
pub const BLUETOOTH_EMPTY_HEIGHT: f32 = 36.0;

pub fn bluetooth_widget_height(device_count: usize, max_height: f32) -> f32 {
    let base_height = BLUETOOTH_PADDING * 2.0
        + BLUETOOTH_HEADER_ROW_HEIGHT
        + BLUETOOTH_GAP
        + BLUETOOTH_DIVIDER_HEIGHT
        + BLUETOOTH_GAP;
    let content = if device_count == 0 {
        BLUETOOTH_EMPTY_HEIGHT
    } else {
        device_count as f32 * DEVICE_ROW_HEIGHT
    };
    (base_height + content).min(max_height).round()
}

pub fn bluetooth_widget_width(devices: &[BluetoothDevice], window: &Window) -> f32 {
    const MIN_WIDTH: f32 = 160.0;
    const MAX_WIDTH: f32 = 420.0;
    const SWITCH_ROW_CHROME: f32 = 104.0;
    const PAIR_ROW_CHROME: f32 = 110.0;

    let max_row = devices
        .iter()
        .map(|d| {
            let name_w = measure_text_width(&d.name, 14.0, FontWeight::BOLD, window);
            let addr_w = measure_text_width(&d.address.to_string(), 12.0, FontWeight::NORMAL, window);
            let chrome = if d.paired { SWITCH_ROW_CHROME } else { PAIR_ROW_CHROME };
            chrome + name_w.max(addr_w)
        })
        .fold(MIN_WIDTH, f32::max);

    max_row.clamp(MIN_WIDTH, MAX_WIDTH).ceil()
}

pub struct BluetoothWidget {
    pub(super) bluetooth_service: Arc<Mutex<BluetoothService>>,
    pub(super) bluetooth_enabled: bool,
    pub(super) powered: bool,
    pub(super) devices: Vec<BluetoothDevice>,
    pub(super) refreshing: bool,
    pub(super) last_updated: Instant,
    pub(super) last_elapsed_label: String,
    pub(super) size: DynamicSize,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for BluetoothWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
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
            size: DynamicSize::default(),
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));

        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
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
        })
        .detach();

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_color = if self.powered {
            crate::config::text_color()
        } else {
            crate::config::text_color_alpha(0x66)
        };
        let test_mode = !self.bluetooth_enabled;

        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(BLUETOOTH_HEADER_ROW_HEIGHT))
            .gap(px(6.))
            .child(header_icon_button(
                "settings-button",
                "icons/settings.svg",
                16.0,
                |_: &ClickEvent, _, _| {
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
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.toggle_power(cx);
                            }))
                            .child(render_switch(self.powered)),
                    )
                    .when(test_mode, |element| {
                        element.child(
                            div()
                                .text_xs()
                                .text_color(crate::config::power_color())
                                .child("(Test)"),
                        )
                    }),
            )
            .child(div().flex_1())
            .child(refresh_button(
                "refresh-button",
                self.refreshing,
                self.last_updated,
                cx.listener(|this, _: &ClickEvent, _, cx| {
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
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_device_connected(address, !connected, cx);
                    }),
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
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
                        .flex_none()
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
        self.size.sync(
            window,
            cx,
            self.popup.corners,
            self.popup.is_closing(),
            |window| {
                (
                    crate::bluetooth_widget_width(&self.devices, window),
                    crate::bluetooth_widget_height(self.devices.len(), 400.0),
                )
            },
        );

        let body = self
            .popup
            .panel_body("root", cx)
            .gap(px(BLUETOOTH_GAP))
            .p(px(BLUETOOTH_PADDING))
            .text_sm()
            .child(self.render_header(cx))
            .child(horizontal_divider())
            .child(self.render_device_list(cx));

        self.popup.wrap_viewport("bluetooth-widget", window, body)
    }
}
