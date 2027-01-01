use gpui::prelude::*;
use gpui::{
    div, px, Context, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Render, Stateful, Window,
};

use super::animation::wrap_widget_animation_with_popup_corners;
use super::lifecycle::{PopupLifecycle, PopupWidget};
use super::swipe::{finish_swipe_close, get_swipe_state, update_swipe_close_drag, SwipeState};
use super::window::CORNER_FILLET_SIZE;

impl PopupLifecycle {
    pub fn on_pointer_down(&mut self, y: f32) {
        self.mouse_down = true;
        self.swipe_start_y = Some(y);
        self.swipe_ignore = false;
    }

    pub fn on_pointer_move<T: 'static + Render>(
        &mut self,
        event: &MouseMoveEvent,
        widget_height: f32,
        cx: &mut Context<T>,
    ) {
        if cx.has_active_or_platform_drag() {
            self.swipe_ignore = true;
            return;
        }
        if !self.mouse_down || self.swipe_ignore || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if let Some(start_y) = self.swipe_start_y {
            if update_swipe_close_drag(start_y, event.position.y.as_f32(), widget_height) {
                cx.notify();
            }
        }
    }

    pub fn on_pointer_up<T: 'static + Render>(
        &mut self,
        y: f32,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        self.mouse_down = false;
        let Some(start_y) = self.swipe_start_y.take() else {
            self.swipe_ignore = false;
            return;
        };
        let ignored = self.swipe_ignore || cx.has_active_or_platform_drag();
        self.swipe_ignore = false;
        if ignored {
            return;
        }
        if finish_swipe_close(start_y, y) {
            self.start_close(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn attach_swipe_handlers<T: 'static + Render>(
        el: Stateful<Div>,
        cx: &mut Context<T>,
        get_popup: fn(&mut T) -> &mut PopupLifecycle,
    ) -> Stateful<Div> {
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, _| {
                get_popup(this).on_pointer_down(event.position.y.as_f32());
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
            let h = window.viewport_size().height.as_f32();
            get_popup(this).on_pointer_move(event, h, cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                get_popup(this).on_pointer_up(event.position.y.as_f32(), window, cx);
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                get_popup(this).on_pointer_up(event.position.y.as_f32(), window, cx);
            }),
        )
    }

    /// Creates the standard themed, corner-rounded root panel container without
    /// swipe handlers (for widgets with custom pointer/slider drag handling).
    pub fn panel_body_raw(&self, id: impl Into<ElementId>) -> Stateful<Div> {
        self.corners
            .apply_bottom_rounding(
                div()
                    .id(id)
                    .w_full()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col(),
            )
            .bg(crate::config::theme_color())
            .text_color(crate::config::text_color())
    }

    /// Creates the standard themed, corner-rounded root panel container with
    /// swipe-up-to-close handlers automatically attached.
    pub fn panel_body<T: PopupWidget>(
        &self,
        id: impl Into<ElementId>,
        cx: &mut Context<T>,
    ) -> Stateful<Div> {
        Self::attach_swipe_handlers(self.panel_body_raw(id), cx, T::popup_mut)
    }

    /// Wraps a popup panel with the shared open/close/drag animation and fillets.
    pub fn wrap_panel(
        &self,
        base_id: &'static str,
        height: f32,
        body: impl IntoElement,
    ) -> impl IntoElement {
        if self.is_hidden()
            || (self.preparing
                && !self.is_closing()
                && matches!(get_swipe_state(), SwipeState::Idle))
        {
            return div()
                .size_full()
                .when(self.corners.show_left(), |el| el.pl(px(CORNER_FILLET_SIZE)))
                .when(self.corners.show_right(), |el| el.pr(px(CORNER_FILLET_SIZE)))
                .opacity(0.)
                .child(body)
                .into_any_element();
        }
        wrap_widget_animation_with_popup_corners(
            base_id,
            self.close_started.is_some(),
            height,
            self.corners,
            body,
        )
    }

    /// Convenience wrapper using the current viewport height for animated travel.
    pub fn wrap_viewport(
        &self,
        base_id: &'static str,
        window: &Window,
        body: impl IntoElement,
    ) -> impl IntoElement {
        self.wrap_panel(base_id, window.viewport_size().height.as_f32(), body)
    }
}
