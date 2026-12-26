use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, px, rgb, rgba, svg, App, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent,
    MouseUpEvent, Render, Subscription, Window,
};

use crate::ui::device_row::render_switch;
use crate::ui::{wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION};
use crate::wifi::{WifiNetwork, WifiService};

const HEADER_HEIGHT: f32 = 50.0;
pub const WIFI_PADDING: f32 = 8.0;
pub const WIFI_HEADER_ROW_HEIGHT: f32 = 36.0;
pub const WIFI_GAP: f32 = 4.0;
pub const WIFI_DIVIDER_HEIGHT: f32 = 1.0;
pub const WIFI_EMPTY_HEIGHT: f32 = 36.0;
pub const WIFI_ROW_HEIGHT: f32 = 50.0;

pub struct WifiWidget {
    wifi_service: Arc<Mutex<WifiService>>,
    enabled: bool,
    networks: Vec<WifiNetwork>,
    refreshing: bool,
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    swipe_ignore: bool,
    was_active: bool,
    close_started: Option<Instant>,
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

fn render_network_row(
    network: &WifiNetwork,
    toggle_handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let ssid = network.ssid.clone();
    let subtitle = format!("{}% • {}", network.signal, network.security);

    div()
        .id(format!("wifi-row-{ssid}"))
        .flex()
        .flex_row()
        .items_center()
        .h(px(WIFI_ROW_HEIGHT))
        .gap(px(8.))
        .px(px(8.))
        .rounded_sm()
        .hover(|style| style.bg(rgba(0xffffff1a)))
        .child(
            svg()
                .path("icons/wifi.svg")
                .size(px(16.))
                .flex_none()
                .text_color(if network.connected {
                    rgb(0x2ecc71)
                } else {
                    rgb(0xffffff)
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_sm()
                        .truncate()
                        .child(network.ssid.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgba(0xffffffb3))
                        .truncate()
                        .child(subtitle),
                ),
        )
        .child(
            div()
                .id(format!("wifi-connect-{ssid}"))
                .cursor_pointer()
                .on_click(toggle_handler)
                .child(render_switch(network.connected)),
        )
}

impl WifiWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        wifi_service: Arc<Mutex<WifiService>>,
        enabled: bool,
        networks: Vec<WifiNetwork>,
    ) -> Self {
        let mut this = Self {
            wifi_service,
            enabled,
            networks,
            refreshing: false,
            mouse_down: false,
            swipe_start: None,
            swipe_ignore: false,
            was_active: window.is_window_active(),
            close_started: None,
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

            if !this.mouse_down {
                this.start_close(window, cx);
                return;
            }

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

        if this.enabled {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| this.refresh_networks(cx));
            })
            .detach();
        }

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

    fn refresh_networks(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;

        let service = self.wifi_service.clone();
        cx.spawn(async move |this, cx| {
            let (networks, actual_enabled) = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(service) => (service.rescan_networks(), service.is_enabled()),
                        Err(_) => (Vec::new(), false),
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                this.networks = networks;
                this.enabled = actual_enabled;
                this.refreshing = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_power(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.enabled;
        self.enabled = enabled;
        cx.notify();

        let service = self.wifi_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(service) => service.set_enabled(enabled),
                        Err(_) => Err(anyhow::anyhow!("Wi-Fi service lock poisoned")),
                    }
                })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to change Wi-Fi power: {error:#}");
            }

            let _ = this.update(cx, |this, cx| this.refresh_networks(cx));
        })
        .detach();
    }

    fn set_network_connected(&mut self, ssid: String, connect: bool, cx: &mut Context<Self>) {
        for network in &mut self.networks {
            if network.ssid == ssid {
                network.connected = connect;
            } else if connect {
                network.connected = false;
            }
        }
        cx.notify();

        let service = self.wifi_service.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match service.lock() {
                        Ok(service) => {
                            if connect {
                                service.connect(&ssid)
                            } else {
                                service.disconnect(&ssid)
                            }
                        }
                        Err(_) => Err(anyhow::anyhow!("Wi-Fi service lock poisoned")),
                    }
                })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to change Wi-Fi connection: {error:#}");
            }

            let _ = this.update(cx, |this, cx| this.refresh_networks(cx));
        })
        .detach();
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_color = if self.enabled {
            rgb(0xffffff)
        } else {
            rgb(0x666666)
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(WIFI_HEADER_ROW_HEIGHT))
            .gap(px(6.))
            .child(icon_button(
                "wifi-settings-button",
                "icons/settings.svg",
                |_: &ClickEvent, _window, _cx| {
                    let _ = std::process::Command::new("nm-connection-editor").spawn();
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
                            .path("icons/wifi.svg")
                            .size(px(18.))
                            .flex_none()
                            .text_color(icon_color),
                    )
                    .child(
                        div()
                            .id("wifi-power-toggle")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.toggle_power(cx);
                            }))
                            .child(render_switch(self.enabled)),
                    ),
            )
            .child(div().flex_1())
            .child(icon_button(
                "wifi-refresh-button",
                "icons/refresh.svg",
                cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.refresh_networks(cx);
                }),
            ))
    }

    fn render_network_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .networks
            .iter()
            .map(|network| {
                let ssid = network.ssid.clone();
                let connected = network.connected;
                render_network_row(
                    network,
                    cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_network_connected(ssid.clone(), !connected, cx);
                    }),
                )
            })
            .collect::<Vec<_>>();

        div()
            .id("wifi-network-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scrollbar_width(px(0.))
            .when(self.networks.is_empty(), |element| {
                element.child(
                    div()
                        .h(px(WIFI_EMPTY_HEIGHT))
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .text_color(rgba(0xffffffb3))
                        .child(if self.enabled {
                            "No networks found"
                        } else {
                            "Wi-Fi is turned off"
                        }),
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
            return;
        }

        let swipe_distance = start_y - y;
        let swipe_time = started_at.elapsed().as_secs_f64();
        if swipe_distance > 150.0 && swipe_time < 0.5 {
            self.start_close(window, cx);
        }
    }
}

impl Render for WifiWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.close_started.is_none() {
            let target_w = crate::wifi_widget_width(&self.networks, window) + 72.0;
            let target_h = crate::wifi_widget_height(self.networks.len(), 400.0);
            let current = window.viewport_size();
            if (f32::from(current.width) - target_w).abs() > 0.5
                || (f32::from(current.height) - target_h).abs() > 0.5
            {
                window.resize(gpui::size(px(target_w), px(target_h)));
            }
        }

        let body = div()
            .id("wifi-root")
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(WIFI_GAP))
            .p(px(WIFI_PADDING))
            .rounded_b(px(12.))
            .bg(rgba(0x000000ff))
            .text_color(rgb(0xffffff))
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                    this.mouse_down = true;
                    let y = event.position.y.as_f32();
                    this.swipe_start = Some((y, Instant::now()));
                    this.swipe_ignore = y > HEADER_HEIGHT;
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event.position.y.as_f32(), window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, _cx| {
                    this.mouse_down = false;
                    this.swipe_start = None;
                    this.swipe_ignore = false;
                }),
            )
            .child(self.render_header(cx))
            .child(div().h(px(WIFI_DIVIDER_HEIGHT)).w_full().bg(rgba(0xffffff33)))
            .child(self.render_network_list(cx));

        wrap_widget_animation_with_corners(
            "wifi-widget",
            self.close_started.is_some(),
            window.viewport_size().height.as_f32(),
            false,
            body,
        )
    }
}
