use std::time::Duration;

use gpui::{
    div, img, prelude::*, px, rgba, svg, Animation, AnimationExt, AnyElement, Context, FontWeight,
    MouseButton, MouseDownEvent,
};

use crate::ui::popup::corner_outline;
use crate::ui::{close_ease, macos_swipe_ease};

use super::{track_pill_bounds, PopupKind, TopBar};

impl TopBar {
    pub(super) fn render_tray(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state;
        let show_outline = !s.tray_items.is_empty() && crate::config::tray_outline_enabled();
        let mut tray_row = div()
            .id("tray")
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .px(px(4.))
            .when(show_outline, |el| el.py(px(2.)));

        if show_outline {
            tray_row = corner_outline(tray_row, crate::config::text_color_alpha(0x44), 9.0, 5.0);
        }

        for (idx, item) in s.tray_items.iter().enumerate() {
            let key_left = item.key.clone();
            let key_mid = item.key.clone();
            let key_right = item.key.clone();
            let hover_key = format!("tray-{}", item.key);
            let hover_key_cb = hover_key.clone();
            let is_hovered = self.hovered.as_deref() == Some(hover_key.as_str());

            let icon_el: AnyElement = if let Some(path) = &item.icon_path {
                img(path.clone()).w(px(16.)).h(px(16.)).into_any_element()
            } else if let Some(pixmap) = &item.icon_pixmap {
                img(pixmap.clone()).w(px(16.)).h(px(16.)).into_any_element()
            } else {
                let initial = item
                    .title
                    .chars()
                    .next()
                    .or_else(|| item.icon_name.chars().next())
                    .unwrap_or('•')
                    .to_string();
                div()
                    .text_size(px(12.))
                    .text_color(crate::config::text_color())
                    .child(initial)
                    .into_any_element()
            };

            tray_row = tray_row.child(
                div()
                    .id(("tray-item", idx))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.))
                    .h(px(22.))
                    .rounded(px(11.))
                    .cursor_pointer()
                    .bg(if is_hovered {
                        crate::config::text_color_alpha(0x1a)
                    } else {
                        rgba(0x00000000)
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(hover_key_cb.clone());
                        } else if this.hovered.as_deref() == Some(hover_key_cb.as_str()) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            if let Some(tray) = &this.tray_service {
                                tray.activate(
                                    &key_left,
                                    event.position.x.as_f32() as i32,
                                    event.position.y.as_f32() as i32,
                                );
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            if let Some(tray) = &this.tray_service {
                                tray.secondary_activate(
                                    &key_mid,
                                    event.position.x.as_f32() as i32,
                                    event.position.y.as_f32() as i32,
                                );
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if let Some(handle) = this.tray_menu_window.take() {
                                if handle
                                    .update(cx, |popup, window, cx| popup.start_close(window, cx))
                                    .is_ok()
                                {
                                    return;
                                }
                            }
                            if let Some(tray) = &this.tray_service {
                                let x = event.position.x.as_f32() as i32;
                                let y = event.position.y.as_f32() as i32;
                                let menu_rx = tray.context_menu(&key_right, x, y);
                                let bar_width = this.bar_width;
                                cx.spawn(async move |this, cx| {
                                    if let Ok(menu) = menu_rx.await {
                                        let _ = this.update(cx, |this, cx| {
                                            this.open_tray_menu(menu, bar_width, cx);
                                        });
                                    }
                                })
                                .detach();
                            }
                        }),
                    )
                    .child(icon_el),
            );
        }

        tray_row.into_any_element()
    }

    pub(super) fn render_hardware(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state;
        let hw_hovered = self.hovered.as_deref() == Some("hardware");
        let hw_chip = |label: &'static str, value: String, color: gpui::Rgba| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(1.))
                .rounded_full()
                .bg(crate::config::text_color_alpha(0x14))
                .text_size(px(12.))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(label),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(crate::config::hardware_color())
                        .child(value),
                )
        };

        let mut hardware = div()
            .id("hardware")
            .flex()
            .flex_row()
            .items_center()
            .rounded_full()
            .when(self.hardware_expanded, |el| {
                el.bg(crate::config::text_color_alpha(0x14))
                    .border_1()
                    .border_color(crate::config::secondary_accent_color_alpha(0x55))
                    .pl(px(4.))
            });

        if self.hardware_expanded {
            let closing = self.hardware_closing;
            let anim = if closing {
                Animation::new(Duration::from_millis(260)).with_easing(close_ease)
            } else {
                Animation::new(Duration::from_millis(260)).with_easing(macos_swipe_ease)
            };
            let drawer = div()
                .id("hardware-drawer")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .overflow_hidden()
                .child(hw_chip("C", format!("{}%", s.cpu_pct), crate::config::cpu_color()))
                .child(hw_chip("M", format!("{}%", s.mem_pct), crate::config::memory_color()))
                .child(hw_chip("D", format!("{}%", s.disk_pct), crate::config::disk_color()))
                .child(hw_chip("P", s.power_watts.clone(), crate::config::power_color()))
                .with_animation(
                    ("hardware-drawer-anim", usize::from(closing)),
                    anim,
                    move |el, delta| {
                        let ratio = if closing { 1.0 - delta } else { delta };
                        el.w(px(ratio * 215.0)).opacity(ratio)
                    },
                );
            hardware = hardware.child(drawer);
        }

        hardware
            .child(
                div()
                    .id("hardware-button")
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(15.))
                    .cursor_pointer()
                    .bg(if hw_hovered {
                        crate::config::text_color_alpha(0x1a)
                    } else {
                        rgba(0x00000000)
                    })
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some("hardware".to_string());
                        } else if this.hovered.as_deref() == Some("hardware") {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event, _, cx| this.toggle_hardware_widget(event, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event, _, cx| {
                            this.record_position("hardware", event, cx);
                            this.hardware_anim_gen = this.hardware_anim_gen.wrapping_add(1);
                            let gen = this.hardware_anim_gen;
                            if this.hardware_expanded && !this.hardware_closing {
                                this.hardware_closing = true;
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(260))
                                        .await;
                                    let _ = this.update(cx, |this, cx| {
                                        if this.hardware_anim_gen == gen && this.hardware_closing {
                                            this.hardware_expanded = false;
                                            this.hardware_closing = false;
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                            } else {
                                this.hardware_expanded = true;
                                this.hardware_closing = false;
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        svg()
                            .path("icons/cpu.svg")
                            .size(px(15.))
                            .flex_none()
                            .text_color(crate::config::clock_color()),
                    )
                    .child(track_pill_bounds(
                        PopupKind::Hardware,
                        self.pill_bounds.clone(),
                    )),
            )
            .into_any_element()
    }
}
