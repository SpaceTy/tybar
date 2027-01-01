use gpui::prelude::*;
use gpui::{div, px, Context, FontWeight};

use crate::ui::popup::horizontal_divider;
use crate::wifi::{AccessPoint, WifiNetwork};

use super::{WifiWidget, WIFI_GAP, WIFI_HEADER_ROW_HEIGHT, WIFI_ROW_HEIGHT};

pub(super) fn ap_identity(ap: &AccessPoint) -> String {
    format!("{} · {}", ap.bssid, ap.device)
}

pub(super) fn ap_label(ap: &AccessPoint) -> String {
    let strength = ap.signal.map_or("Offline".into(), |s| format!("{s}%"));
    let state = if ap.blocked {
        " · Blocked"
    } else if ap.connected {
        " · Connected"
    } else {
        ""
    };
    let band = match ap.frequency_mhz {
        Some(2400..=2500) => " · 2.4 GHz".into(),
        Some(4900..=5924) => " · 5 GHz".into(),
        Some(5925..=7125) => " · 6 GHz".into(),
        Some(57000..=71000) => " · 60 GHz".into(),
        Some(mhz) => format!(" · {mhz} MHz"),
        None => String::new(),
    };
    let channel = ap
        .channel
        .map(|ch| format!(" · Ch {ch}"))
        .unwrap_or_default();
    format!("{strength}{band}{channel}{state}")
}

impl WifiWidget {
    pub(super) fn render_aps(&self, network: &WifiNetwork, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if self.applying {
            "Applying…"
        } else if self.failed {
            "Block change failed"
        } else {
            "Access points"
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(WIFI_GAP))
            .child(
                div()
                    .h(px(WIFI_HEADER_ROW_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::BOLD).child(title))
                    .child(div().flex_1().truncate().text_xs().child(network.ssid.clone())),
            )
            .child(horizontal_divider())
            .child(
                div()
                    .id(format!("wifi-aps-{}", network.ssid))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(network.aps.iter().map(|ap| {
                        let ssid = network.ssid.clone();
                        let point = ap.clone();
                        div()
                            .id(format!("{}-{}", ap.device, ap.bssid))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .flex_none()
                            .h(px(WIFI_ROW_HEIGHT))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .text_xs()
                                    .child(ap_identity(ap))
                                    .child(
                                        div()
                                            .text_color(if ap.connected {
                                                crate::config::success_color()
                                            } else {
                                                crate::config::text_color_alpha(0xb3)
                                            })
                                            .child(ap_label(ap)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("block")
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(crate::config::accent_color())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_block(ssid.clone(), point.clone(), cx)
                                    }))
                                    .child(if ap.blocked { "Unblock" } else { "Block" }),
                            )
                    })),
            )
    }
}
