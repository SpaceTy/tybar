use gpui::prelude::*;
use gpui::{
    div, px, svg, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Render, Window,
};

use crate::ui::popup::{horizontal_divider, slider_track_and_thumb};

use super::{
    power_widget_height, PowerAction, PowerWidget, SliderKind, ACTION_ROW_HEIGHT, ICON_WIDTH,
    POWER_GAP, POWER_PADDING, POWER_ROW_HEIGHT, ROW_GAP, ROW_PADDING_X,
};

const THUMB_SIZE: f32 = 18.0;

impl PowerWidget {
    fn render_slider_row(
        &self,
        id: &'static str,
        kind: SliderKind,
        icon_path: &'static str,
        title: &'static str,
        value: f64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (track_left, track_right) = Self::slider_x_bounds();
        let (track, thumb) = slider_track_and_thumb(
            value,
            crate::config::slider_color(),
            (track_right - track_left).max(1.0),
        );

        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PADDING_X))
            .h(px(POWER_ROW_HEIGHT))
            .child(
                div()
                    .w(px(ICON_WIDTH))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg()
                            .path(icon_path)
                            .size(px(20.))
                            .text_color(crate::config::text_color()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color())
                            .child(title),
                    )
                    .child(
                        div()
                            .id((id, 1usize))
                            .relative()
                            .w_full()
                            .h(px(THUMB_SIZE + 4.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.dragging_slider = Some(kind);
                                    this.popup.ignore_swipe();
                                    let val = Self::value_from_x(event.position.x.as_f32());
                                    this.set_slider_value(kind, val, cx);
                                }),
                            )
                            .child(track)
                            .child(thumb),
                    ),
            )
    }

    fn render_power_button(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &'static str,
        action: PowerAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded_xl()
            .cursor_pointer()
            .bg(crate::config::text_color_alpha(0x12))
            .hover(|style| style.bg(crate::config::text_color_alpha(0x24)))
            .active(|style| style.bg(crate::config::text_color_alpha(0x33)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, _| this.popup.ignore_swipe()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.start_close(window, cx);
                action.run();
            }))
            .child(
                svg()
                    .path(icon_path)
                    .size(px(18.))
                    .text_color(crate::config::text_color()),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(crate::config::text_color_alpha(0xd9))
                    .child(label),
            )
    }

    fn render_power_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .h(px(ACTION_ROW_HEIGHT))
            .px(px(4.))
            .child(self.render_power_button(
                "power-logout",
                "icons/logout.svg",
                "Logout",
                PowerAction::Logout,
                cx,
            ))
            .child(self.render_power_button(
                "power-reboot",
                "icons/reboot.svg",
                "Reboot",
                PowerAction::Reboot,
                cx,
            ))
            .child(self.render_power_button(
                "power-soft-reboot",
                "icons/refresh.svg",
                "Soft Reboot",
                PowerAction::SoftReboot,
                cx,
            ))
            .child(self.render_power_button(
                "power-shutdown",
                "icons/power.svg",
                "Shutdown",
                PowerAction::Shutdown,
                cx,
            ))
    }
}

impl Render for PowerWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self
            .popup
            .panel_body_raw("power-root")
            .justify_center()
            .gap(px(POWER_GAP))
            .p(px(POWER_PADDING))
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.popup.on_pointer_down(event.position.y.as_f32());
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some(kind) = this.dragging_slider {
                    let val = Self::value_from_x(event.position.x.as_f32());
                    this.set_slider_value(kind, val, cx);
                    return;
                }
                let h = window.viewport_size().height.as_f32();
                this.popup.on_pointer_move(event, h, cx);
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
            .child(self.render_slider_row(
                "screen-brightness",
                SliderKind::ScreenBrightness,
                "icons/display-brightness.svg",
                "Screen Brightness",
                self.screen_brightness,
                cx,
            ))
            .when(self.has_kbd_brightness, |el| {
                el.child(self.render_slider_row(
                    "kbd-brightness",
                    SliderKind::KbdBrightness,
                    "icons/input-keyboard.svg",
                    "Keyboard Brightness",
                    self.kbd_brightness,
                    cx,
                ))
            })
            .child(horizontal_divider())
            .child(self.render_power_actions(cx));

        self.popup.wrap_panel(
            "power-widget",
            power_widget_height(self.has_kbd_brightness),
            body,
        )
    }
}
