use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, linear_color_stop, linear_gradient, px, rgb, rgba, svg, AnimationExt, App, ClickEvent,
    Context,
    FontWeight, MouseButton, MouseDownEvent, MouseUpEvent, Render, Subscription, Window,
};
use bluer::Address;

use crate::bluetooth::{BluetoothDevice, BluetoothService};
use crate::ui::device_row::{render_device_row, render_switch};
use crate::ui::{close_ease, wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION};

const HEADER_HEIGHT: f32 = 50.0;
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
    resize_anim: Option<(f32, f32, f32, f32, Instant)>,
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    swipe_ignore: bool,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

fn icon_button(
    id: &'static str,
    icon_path: &'static str,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(
            svg()
                .path(icon_path)
                .size(px(16.))
                .text_color(rgb(0xffffff)),
        )
}

fn format_elapsed(since: Instant) -> String {
    let secs = since.elapsed().as_secs();
    if secs < 60 {
        format!("{secs}")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

fn refresh_button(
    id: &'static str,
    spinning: bool,
    last_updated: Instant,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let icon = svg()
        .path("icons/refresh.svg")
        .size(px(22.))
        .text_color(rgb(0xffffff));

    let icon_el: gpui::AnyElement = if spinning {
        icon.with_animation(
            (id, 1usize),
            gpui::Animation::new(Duration::from_millis(1800)).repeat(),
            |el, delta| el.with_transformation(gpui::Transformation::rotate(gpui::percentage(delta))),
        )
        .into_any_element()
    } else {
        icon.into_any_element()
    };

    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(icon_el)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(8.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(format_elapsed(last_updated)),
        )
}

impl BluetoothWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        bluetooth_service: Arc<Mutex<BluetoothService>>,
        bluetooth_enabled: bool,
        powered: bool,
        devices: Vec<BluetoothDevice>,
        flush_right: bool,
    ) -> Self {
        let mut this = Self {
            bluetooth_service,
            bluetooth_enabled,
            powered,
            devices,
            refreshing: false,
            last_updated: Instant::now(),
            resize_anim: None,
            mouse_down: false,
            swipe_start: None,
            swipe_ignore: false,
            was_active: window.is_window_active(),
            close_started: None,
            flush_right,
            _subscriptions: Vec::new(),
        };

        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
                return;
            }

            if !this.was_active {
                return;
            }

            println!("Focus left window");
            if !this.mouse_down {
                println!("Closing window");
                this.start_close(window, cx);
                return;
            }
            println!("Click in progress - delaying auto close");

            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..10 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;

                    let should_stop = match this.update_in(cx, |this, window, cx| {
                        if window.is_window_active() {
                            return true;
                        }
                        if !this.mouse_down {
                            println!("Closing window");
                            this.start_close(window, cx);
                            return true;
                        }
                        false
                    }) {
                        Ok(should_stop) => should_stop,
                        Err(_) => true,
                    };

                    if should_stop {
                        break;
                    }
                }
            })
            .detach();
        });
        this._subscriptions.push(activation_subscription);

        // Defer device loading until after the first frame is presented.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
            let _ = this.update(cx, |this, cx| this.refresh_devices(cx));
        })
        .detach();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if !this.refreshing {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_started.is_some() {
            return;
        }
        self.close_started = Some(Instant::now());
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(WIDGET_CLOSE_DURATION)
                .await;
            let _ = this.update_in(cx, |_this, window, _cx| {
                window.remove_window();
            });
        })
        .detach();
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
                this.devices = devices;
                this.last_updated = Instant::now();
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
            rgb(0xffffff)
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
            .child(icon_button(
                "settings-button",
                "icons/settings.svg",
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
                        .text_color(rgba(0xffffffb3))
                        .child("No devices found"),
                )
            })
            .children(rows)
    }

    fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.mouse_down = false;

        let Some((start_y, started_at)) = self.swipe_start.take() else {
            return;
        };
        let ignored = self.swipe_ignore;
        self.swipe_ignore = false;

        if ignored {
            println!("Swipe ignored (started in list area)");
            return;
        }

        let swipe_distance = start_y - y;
        let _swipe_time = started_at.elapsed().as_secs_f64();
        if swipe_distance >= 80.0 {
            self.start_close(window, cx);
        } else {
            crate::ui::set_swipe_drag_y(None);
            cx.notify();
        }
    }
}

impl Render for BluetoothWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.close_started.is_none() {
            let fillet_extra = if self.flush_right { 36.0 } else { 72.0 };
            let target_w = crate::bluetooth_widget_width(&self.devices, window) + fillet_extra;
            let target_h = crate::bluetooth_widget_height(self.devices.len(), 400.0);
            let current = window.viewport_size();
            let cur_w = f32::from(current.width);
            let cur_h = f32::from(current.height);

            let needs_new_anim = match self.resize_anim {
                Some((_, _, to_w, to_h, _)) => {
                    (to_w - target_w).abs() > 0.5 || (to_h - target_h).abs() > 0.5
                }
                None => (cur_w - target_w).abs() > 0.5 || (cur_h - target_h).abs() > 0.5,
            };
            if needs_new_anim {
                self.resize_anim = Some((cur_w, cur_h, target_w, target_h, Instant::now()));
            }

            if let Some((from_w, from_h, to_w, to_h, started)) = self.resize_anim {
                let raw_t = started.elapsed().as_secs_f32() / WIDGET_CLOSE_DURATION.as_secs_f32();
                if raw_t >= 1.0 {
                    window.resize(gpui::size(px(to_w), px(to_h)));
                    self.resize_anim = None;
                } else {
                    let eased = close_ease(raw_t);
                    let w = (from_w + (to_w - from_w) * eased).round();
                    let h = (from_h + (to_h - from_h) * eased).round();
                    window.resize(gpui::size(px(w), px(h)));
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(16))
                            .await;
                        let _ = this.update(cx, |_this, cx| cx.notify());
                    })
                    .detach();
                }
            }
        }

        let body = div()
            .id("root")
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(BLUETOOTH_GAP))
            .p(px(BLUETOOTH_PADDING))
            .when(self.flush_right, |el| el.rounded_bl(px(12.)))
            .when(!self.flush_right, |el| el.rounded_b(px(12.)))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.mouse_down = true;
                    let y = event.position.y.as_f32();
                    this.swipe_start = Some((y, Instant::now()));
                    this.swipe_ignore = false;
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                if !this.mouse_down || event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let Some((start_y, _)) = this.swipe_start else {
                    return;
                };
                let y = event.position.y.as_f32();
                let dy = start_y - y;
                if dy >= 10.0 {
                    let h = window.viewport_size().height.as_f32();
                    crate::ui::set_swipe_drag_y(Some((h - dy).clamp(0.0, h)));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .child(self.render_header(cx))
            .child(div().h(px(BLUETOOTH_DIVIDER_HEIGHT)).w_full().bg(rgba(0xffffff33)))
            .child(self.render_device_list(cx));

        wrap_widget_animation_with_corners(
            "bluetooth-widget",
            self.close_started.is_some(),
            window.viewport_size().height.as_f32(),
            self.flush_right,
            body,
        )
    }
}
