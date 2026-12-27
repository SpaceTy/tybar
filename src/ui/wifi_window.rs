use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{div, px, rgb, svg, App, ClickEvent, Context, FontWeight, Render, Subscription, Window};

use crate::ui::device_row::render_switch;
use crate::ui::popup::{
    format_elapsed, header_icon_button, refresh_button, PopupCorners, PopupLifecycle,
    ResizeAnimator,
};
use crate::wifi::{WifiNetwork, WifiService};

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
    refresh_gen: u64,
    last_updated: Instant,
    last_elapsed_label: String,
    cached_target_size: Option<(f32, f32)>,
    resize_anim: ResizeAnimator,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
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
        .hover(|style| style.bg(crate::config::text_color_alpha(0x1a)))
        .child(
            svg()
                .path("icons/wifi.svg")
                .size(px(16.))
                .flex_none()
                .text_color(if network.connected {
                    crate::config::success_color()
                } else {
                    crate::config::text_color()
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
                        .text_color(crate::config::text_color_alpha(0xb3))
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
        corners: PopupCorners,
    ) -> Self {
        let mut this = Self {
            wifi_service,
            enabled,
            networks,
            refreshing: false,
            refresh_gen: 0,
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

        if this.enabled {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| this.refresh_networks(cx));
            })
            .detach();
        }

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

    fn refresh_networks(&mut self, cx: &mut Context<Self>) {
        self.refresh_gen = self.refresh_gen.wrapping_add(1);
        let gen = self.refresh_gen;
        let expected_enabled = self.enabled;
        self.refreshing = true;
        cx.notify();

        let _service = self.wifi_service.clone();
        cx.spawn(async move |this, cx| {
            let (networks, actual_enabled) = cx
                .background_executor()
                .spawn(async move {
                    if !expected_enabled {
                        return (Vec::new(), false);
                    }
                    let service = WifiService::new();
                    let enabled = service.is_enabled();
                    if !enabled {
                        (Vec::new(), false)
                    } else {
                        (service.rescan_networks(), true)
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.refresh_gen != gen {
                    return;
                }
                if this.networks != networks {
                    this.networks = networks;
                    this.cached_target_size = None;
                }
                this.enabled = actual_enabled;
                this.last_updated = Instant::now();
                this.last_elapsed_label = "0".to_string();
                this.refreshing = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_power(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.enabled;
        self.enabled = enabled;
        self.refresh_gen = self.refresh_gen.wrapping_add(1);
        self.refreshing = false;
        if !enabled {
            if !self.networks.is_empty() {
                self.networks.clear();
                self.cached_target_size = None;
            }
        }
        cx.notify();

        let _service = self.wifi_service.clone();
        let gen = self.refresh_gen;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { WifiService::new().set_enabled(enabled) })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to change Wi-Fi power: {error:#}");
            }

            if !enabled {
                return;
            }

            // NetworkManager can take a moment after radio on before cached APs appear.
            for delay_ms in [150u64, 600, 1200] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let networks = cx
                    .background_executor()
                    .spawn(async move { WifiService::new().get_networks() })
                    .await;
                let done = this
                    .update(cx, |this, cx| {
                        if this.refresh_gen != gen || !this.enabled {
                            return true;
                        }
                        if !networks.is_empty() {
                            if this.networks != networks {
                                this.networks = networks;
                                this.cached_target_size = None;
                            }
                            cx.notify();
                            return true;
                        }
                        false
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }

            let _ = this.update(cx, |this, cx| {
                if this.refresh_gen == gen && this.enabled {
                    this.refresh_networks(cx);
                }
            });
        })
        .detach();
    }

    fn set_network_connected(&mut self, ssid: String, connect: bool, cx: &mut Context<Self>) {
        // Cancel any in-flight refresh so stale results cannot revert this toggle.
        self.refresh_gen = self.refresh_gen.wrapping_add(1);
        let gen = self.refresh_gen;
        self.refreshing = false;

        for network in &mut self.networks {
            if network.ssid == ssid {
                network.connected = connect;
            } else if connect {
                network.connected = false;
            }
        }
        self.networks.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.signal.cmp(&a.signal))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        cx.notify();

        let _service = self.wifi_service.clone();
        cx.spawn(async move |this, cx| {
            let (result, networks, actual_enabled) = cx
                .background_executor()
                .spawn(async move {
                    let service = WifiService::new();
                    let result = if connect {
                        service.connect(&ssid)
                    } else {
                        service.disconnect(&ssid)
                    };
                    let enabled = service.is_enabled();
                    let networks = if enabled {
                        service.get_networks()
                    } else {
                        Vec::new()
                    };
                    (result, networks, enabled)
                })
                .await;

            if let Err(error) = result {
                eprintln!("Failed to change Wi-Fi connection: {error:#}");
            }

            let _ = this.update(cx, |this, cx| {
                if this.refresh_gen != gen {
                    return;
                }
                if this.networks != networks {
                    this.networks = networks;
                    this.cached_target_size = None;
                }
                this.enabled = actual_enabled;
                this.last_updated = Instant::now();
                this.last_elapsed_label = "0".to_string();
                this.refreshing = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_color = if self.enabled {
            crate::config::text_color()
        } else {
            rgb(0x666666)
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(WIFI_HEADER_ROW_HEIGHT))
            .gap(px(6.))
            .child(header_icon_button(
                "wifi-settings-button",
                "icons/settings.svg",
                16.0,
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
            .child(refresh_button(
                "wifi-refresh-button",
                self.refreshing,
                self.last_updated,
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
                        .text_color(crate::config::text_color_alpha(0xb3))
                        .child(if self.enabled {
                            "No networks found"
                        } else {
                            "Wi-Fi is turned off"
                        }),
                )
            })
            .children(rows)
    }

}

impl Render for WifiWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.popup.is_closing() {
            let corners = self.popup.corners;
            let (target_w, target_h) = *self.cached_target_size.get_or_insert_with(|| {
                let w = crate::wifi_widget_width(&self.networks, window) + corners.extra_width();
                let h = crate::wifi_widget_height(self.networks.len(), 400.0);
                (w, h)
            });
            self.resize_anim.tick(target_w, target_h, window, cx);
        }

        let body = PopupLifecycle::attach_swipe_handlers(
            self.popup
                .corners
                .apply_bottom_rounding(
                    div()
                        .id("wifi-root")
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .gap(px(WIFI_GAP))
                        .p(px(WIFI_PADDING)),
                )
                .bg(crate::config::theme_color())
                .text_color(crate::config::text_color())
                .text_sm(),
            cx,
            |w| &mut w.popup,
        )
        .child(self.render_header(cx))
        .child(div().h(px(WIFI_DIVIDER_HEIGHT)).w_full().bg(crate::config::text_color_alpha(0x33)))
        .child(self.render_network_list(cx));

        self.popup.wrap_panel(
            "wifi-widget",
            window.viewport_size().height.as_f32(),
            body,
        )
    }
}
