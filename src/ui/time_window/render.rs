use gpui::prelude::*;
use gpui::{
    px, Context, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render,
    Window,
};

use crate::ui::popup::horizontal_divider;

use super::state::{filtered_regions, region_label, TIME_GAP, TIME_PADDING};
use super::TimeWidget;

impl Render for TimeWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all_matches = filtered_regions(&self.search_query);
        let match_count = all_matches.len();

        if self.picker_anim.tick(window, cx).is_some() {
            let h = self.current_height_for_rows(match_count);
            self.resize_to_height(h, window);
        }

        let picker_progress = self.picker_anim.value();
        let current_height = self.current_height_for_rows(match_count);
        let timer_snapshot = self.timer.lock().map(|t| t.clone()).unwrap_or_default();
        let current_tz = self
            .world_tz
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "America/New_York".to_string());
        let current_region = region_label(&current_tz);

        let body = self
            .popup
            .panel_body_raw("time-widget-root")
            .track_focus(&self.focus_handle)
            .justify_start()
            .gap(px(TIME_GAP))
            .p(px(TIME_PADDING))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.popup.on_pointer_down(event.position.y.as_f32());
                    this.unfocus_search(cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.dial_dragging {
                    this.update_dial_drag(event.position, cx);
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
            .child(self.render_timer_section(&timer_snapshot, cx))
            .child(horizontal_divider())
            .child(self.render_world_header(cx))
            .child(self.render_world_display(current_region, cx))
            .when(self.picker_open || picker_progress > 0.001, |el| {
                el.child(self.render_picker_section(all_matches, &current_tz, picker_progress, cx))
            });

        self.popup.wrap_panel("time-widget", current_height, body)
    }
}
