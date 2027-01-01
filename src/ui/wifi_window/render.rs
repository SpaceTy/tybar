use gpui::prelude::*;
use gpui::{div, px, svg, App, ClickEvent, Context, FontWeight, Render, Window};

use crate::ui::device_row::render_switch;
use crate::ui::popup::{
    header_icon_button, horizontal_divider, measure_text_width, refresh_button,
    set_input_region_size, vertical_divider,
};
use crate::ui::{WIDGET_CLOSE_DURATION, WIDGET_OPEN_DURATION};
use crate::wifi::WifiNetwork;

use super::aps::{ap_identity, ap_label};
use super::{
    WifiWidget, AP_RESERVE, WIFI_DIVIDER_HEIGHT, WIFI_EMPTY_HEIGHT, WIFI_GAP,
    WIFI_HEADER_ROW_HEIGHT, WIFI_PADDING, WIFI_ROW_HEIGHT,
};

fn render_network_row(
    network: &WifiNetwork,
    expanded: bool,
    expand_handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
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
        .flex_none()
        .cursor_pointer()
        .on_click(expand_handler)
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
                .text_color(crate::config::accent_color())
                .child(if expanded { "‹" } else { "›" }),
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
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_color = if self.enabled {
            crate::config::text_color()
        } else {
            crate::config::text_color_alpha(0x66)
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(WIFI_HEADER_ROW_HEIGHT))
            .flex_none()
            .gap(px(6.))
            .child(header_icon_button(
                "wifi-settings-button",
                "icons/settings.svg",
                16.0,
                |_: &ClickEvent, _, _| {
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
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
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
                cx.listener(|this, _: &ClickEvent, _, cx| this.refresh_networks(cx)),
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
                    self.expanded.as_ref() == Some(&ssid),
                    cx.listener({
                        let name = ssid.clone();
                        move |this, _: &ClickEvent, window, cx| {
                            let opening = this.expanded.as_ref() != Some(&name);
                            this.expanded = opening.then(|| name.clone());
                            if opening {
                                this.shown_ssid = Some(name.clone());
                            }
                            this.reveal.animate_to(
                                if opening { 1. } else { 0. },
                                if opening { WIDGET_OPEN_DURATION } else { WIDGET_CLOSE_DURATION },
                                opening,
                                window,
                                cx,
                            );
                            this.cached_target_size = None;
                            this.failed = false;
                            cx.notify();
                        }
                    }),
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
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
        let _ = self.reveal.tick(window, cx);
        if self.expanded.is_none() && !self.reveal.is_animating() {
            self.shown_ssid = None;
        }
        let selected = self
            .networks
            .iter()
            .find(|n| Some(&n.ssid) == self.shown_ssid.as_ref());
        let chrome = WIFI_PADDING * 2. + self.popup.corners.extra_width();
        if !self.popup.is_closing() {
            let (target_w, target_h) = *self.cached_target_size.get_or_insert_with(|| {
                if self.main_width == 0. {
                    self.main_width =
                        crate::wifi_widget_width(&self.networks, window) - WIFI_PADDING * 2.;
                }
                let w = self.main_width + chrome + AP_RESERVE;
                let mut count = self.networks.len();
                if let Some(network) = selected.filter(|_| self.expanded.is_some()) {
                    count = count.max(network.aps.len());
                    let measure = |text: &str| {
                        measure_text_width(text, 12., FontWeight::NORMAL, window)
                    };
                    let row = network
                        .aps
                        .iter()
                        .map(|ap| measure(&ap_identity(ap)).max(measure(&ap_label(ap))))
                        .fold(0., f32::max);
                    let header =
                        measure_text_width("Block change failed", 14., FontWeight::BOLD, window)
                            + measure(&network.ssid);
                    self.panel_width = (row + measure("Unblock")).max(header).min(340.).ceil()
                        + 24.
                        + WIFI_DIVIDER_HEIGHT;
                }
                (w, crate::wifi_widget_height(count, 400.0))
            });
            self.resize_anim.tick(target_w, target_h, window, cx);
        }

        let reveal_width = if selected.is_some() {
            (self.panel_width * self.reveal.value()).round()
        } else {
            0.
        };
        let width = self.main_width + chrome + reveal_width;
        let height = window.viewport_size().height.as_f32();
        if !self.popup.is_closing() {
            set_input_region_size(&mut self.input_size, width, height, window);
        }
        let body = self
            .popup
            .panel_body("wifi-root", cx)
            .flex_row()
            .gap(px(WIFI_GAP))
            .p(px(WIFI_PADDING))
            .text_sm()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(self.main_width))
                    .gap(px(WIFI_GAP))
                    .child(self.render_header(cx))
                    .child(horizontal_divider())
                    .child(self.render_network_list(cx)),
            )
            .when_some(selected.filter(|_| reveal_width > 0.), |body, network| {
                body.child(vertical_divider()).child(
                    div()
                        .flex()
                        .flex_none()
                        .w(px(self.panel_width - WIFI_DIVIDER_HEIGHT - 2. * WIFI_GAP))
                        .child(self.render_aps(network, cx)),
                )
            });

        div()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .child(self.popup.wrap_panel("wifi-widget", height, body))
    }
}
