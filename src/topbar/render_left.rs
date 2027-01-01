use std::process::Stdio;

use gpui::{
    div, prelude::*, px, rgb, rgba, svg, AnyElement, Context, FontWeight, MouseButton, ScrollEvent,
};

use super::system::{niri_cmd, spawn_detached};
use super::{TopBar, BAR_HEIGHT};

impl TopBar {
    pub(super) fn render_arch(&self, cx: &mut Context<Self>) -> AnyElement {
        self.module_pill(
            "arch",
            Some(("icons/arch.svg", crate::config::arch_logo_rgb())),
            "",
            15.0,
            cx,
        )
        .mr(px(0.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event, _, cx| {
                this.record_position("arch", event, cx);
                if !this.dismiss_visible_launcher(cx) {
                    this.toggle_launcher_widget(cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event, _, cx| {
                this.record_position("arch", event, cx);
                spawn_detached("niri", &["msg", "action", "show-hotkey-overlay"]);
            }),
        )
        .into_any_element()
    }

    pub(super) fn render_appmenu(&self, cx: &mut Context<Self>) -> AnyElement {
        self.module_pill("appmenu", None, "", 15.0, cx)
            .min_w(px(120.))
            .h(px(BAR_HEIGHT))
            .mr(px(0.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.launcher_click_armed = !this.dismiss_visible_launcher(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.launcher_click_armed = false),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if std::mem::take(&mut this.launcher_click_armed) && this.swipe_target.is_none()
                    {
                        this.toggle_launcher_widget(cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("appmenu", event, cx);
                    spawn_detached("niri", &["msg", "action", "show-hotkey-overlay"]);
                }),
            )
            .into_any_element()
    }

    pub(super) fn render_workspaces(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut ws_row = div()
            .id("workspaces")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .px(px(4.))
            .on_scroll(cx.listener(|_, event: &ScrollEvent, _, cx| {
                let delta_y = event.delta.pixel_delta(px(16.)).y.as_f32();
                if delta_y > 0.0 {
                    cx.background_executor()
                        .spawn(async move {
                            if !crate::language::niri_send_action("{\"FocusWorkspaceUp\":{}}") {
                                spawn_detached("niri", &["msg", "action", "focus-workspace-up"]);
                            }
                        })
                        .detach();
                } else if delta_y < 0.0 {
                    cx.background_executor()
                        .spawn(async move {
                            if !crate::language::niri_send_action("{\"FocusWorkspaceDown\":{}}") {
                                spawn_detached("niri", &["msg", "action", "focus-workspace-down"]);
                            }
                        })
                        .detach();
                }
            }));

        for ws in &self.state.workspaces {
            if !(ws.idx <= 5 || ws.is_focused || ws.is_urgent || ws.has_windows) {
                continue;
            }
            let idx = ws.idx;
            let ws_key = format!("ws-{idx}");
            let is_hovered = self.hovered.as_deref() == Some(ws_key.as_str());
            let bg_color = if ws.is_focused {
                let mut h = crate::config::highlight_color();
                h.a = 0.25;
                h
            } else if is_hovered {
                crate::config::text_color_alpha(0x1a)
            } else {
                rgba(0x00000000)
            };
            let ws_key_hover = ws_key.clone();
            ws_row = ws_row.child(
                div()
                    .id(("ws", idx as usize))
                    .px(px(7.))
                    .py(px(1.))
                    .rounded(px(15.))
                    .cursor_pointer()
                    .bg(bg_color)
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(crate::config::workspace_text_color())
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let changed = if *hovered {
                            if this.hovered.as_deref() != Some(ws_key_hover.as_str()) {
                                this.hovered = Some(ws_key_hover.clone());
                                true
                            } else {
                                false
                            }
                        } else if this.hovered.as_deref() == Some(ws_key_hover.as_str()) {
                            this.hovered = None;
                            true
                        } else {
                            false
                        };
                        if changed {
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            cx.background_executor()
                                .spawn(async move {
                                    let action = format!(
                                        "{{\"FocusWorkspace\":{{\"reference\":{{\"Index\":{idx}}}}}}}"
                                    );
                                    if !crate::language::niri_send_action(&action) {
                                        let mut cmd = niri_cmd();
                                        let _ = cmd
                                            .args([
                                                "msg",
                                                "action",
                                                "focus-workspace",
                                                &idx.to_string(),
                                            ])
                                            .stdin(Stdio::null())
                                            .stdout(Stdio::null())
                                            .stderr(Stdio::null())
                                            .spawn();
                                    }
                                })
                                .detach();
                        }),
                    )
                    .child(idx.to_string()),
            );
        }

        ws_row.into_any_element()
    }

    pub(super) fn render_language(&self, cx: &mut Context<Self>) -> AnyElement {
        self.module_pill("language", None, self.state.language.clone(), 14.0, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.toggle_language_widget(event, cx)),
            )
            .into_any_element()
    }

    pub(super) fn render_network(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state;
        let network = if s.network_connected {
            let icon_size = 19.0_f32;
            let sig = s.network_signal.unwrap_or(100).min(100) as f32;
            let bars: [(&'static str, f32, f32); 4] = [
                ("icons/wifi-bar-1.svg", 0.0, 25.0),
                ("icons/wifi-bar-2.svg", 25.0, 50.0),
                ("icons/wifi-bar-3.svg", 50.0, 75.0),
                ("icons/wifi-bar-4.svg", 75.0, 100.0),
            ];
            let mut wifi_icon_el = div().relative().size(px(icon_size)).flex_none();
            let icon_color = rgb(crate::config::wifi_icon_rgb());
            let mut dim_color = icon_color;
            dim_color.a = 0x38 as f32 / 255.0;
            for (path, lo, hi) in bars {
                let fill = ((sig - lo) / (hi - lo)).clamp(0.0, 1.0);
                wifi_icon_el = wifi_icon_el
                    .child(
                        svg()
                            .path(path)
                            .size(px(icon_size))
                            .absolute()
                            .top_0()
                            .left_0()
                            .text_color(dim_color),
                    )
                    .when(fill > 0.0, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .h(px(icon_size))
                                .w(px(icon_size * fill))
                                .overflow_hidden()
                                .child(
                                    svg()
                                        .path(path)
                                        .size(px(icon_size))
                                        .flex_none()
                                        .text_color(icon_color),
                                ),
                        )
                    });
            }
            self.module_pill("network", None, "", 14.0, cx)
                .gap(px(8.))
                .child(wifi_icon_el)
                .child(s.network.clone())
        } else {
            self.module_pill(
                "network",
                Some(("icons/wifi.svg", crate::config::wifi_icon_rgb())),
                "Disconnected",
                14.0,
                cx,
            )
        };

        network
            .text_color(crate::config::wifi_text_color())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.toggle_wifi_widget(event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("network", event, cx);
                    spawn_detached("nm-applet", &[]);
                }),
            )
            .into_any_element()
    }
}
