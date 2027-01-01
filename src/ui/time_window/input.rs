use std::f32::consts::PI;

use gpui::{Context, KeyDownEvent, Pixels, Window};

use super::dial::{angle_from_top, shortest_angle_delta};
use super::state::{filtered_regions, SECS_PER_ROTATION};
use super::TimeWidget;

impl TimeWidget {
    pub(super) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.picker_open {
            if event.keystroke.key == "escape" {
                self.start_close(window, cx);
            }
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.picker_open = false;
                self.search_query.clear();
                self.unfocus_search(cx);
                self.animate_picker_to(false, window, cx);
                cx.notify();
            }
            "backspace" => {
                self.search_query.pop();
                self.focus_search(window, cx);
                self.resize_to_content(window);
                cx.notify();
            }
            "enter" => {
                if let Some((_, tz)) = filtered_regions(&self.search_query).first().copied() {
                    self.select_region(tz, window, cx);
                }
            }
            key if key.len() == 1
                && !event.keystroke.modifiers.control
                && !event.keystroke.modifiers.alt =>
            {
                self.search_query.push_str(key);
                self.focus_search(window, cx);
                self.resize_to_content(window);
                cx.notify();
            }
            "space" => {
                self.search_query.push(' ');
                self.focus_search(window, cx);
                self.resize_to_content(window);
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn start_dial_drag(&mut self, pos: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bounds) = self.dial_bounds.lock().ok().and_then(|b| *b) else {
            return;
        };
        let center = bounds.center();
        self.dial_dragging = true;
        self.dial_last_angle = angle_from_top(
            pos.x.as_f32(),
            pos.y.as_f32(),
            center.x.as_f32(),
            center.y.as_f32(),
        );
        self.dial_accum_secs = self
            .timer
            .lock()
            .map(|t| t.remaining_secs as f32)
            .unwrap_or(0.0);
        cx.notify();
    }

    pub(super) fn update_dial_drag(&mut self, pos: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if !self.dial_dragging {
            return;
        }
        let Some(bounds) = self.dial_bounds.lock().ok().and_then(|b| *b) else {
            return;
        };
        let center = bounds.center();
        let angle = angle_from_top(
            pos.x.as_f32(),
            pos.y.as_f32(),
            center.x.as_f32(),
            center.y.as_f32(),
        );
        let delta = shortest_angle_delta(self.dial_last_angle, angle);
        self.dial_last_angle = angle;
        self.dial_accum_secs =
            (self.dial_accum_secs + (delta / (2.0 * PI)) * SECS_PER_ROTATION).max(0.0);
        let snapped = ((self.dial_accum_secs / 15.0).round() * 15.0).max(0.0) as u64;
        if let Ok(mut t) = self.timer.lock() {
            if t.remaining_secs != snapped || t.running || t.finished {
                t.set_duration(snapped);
                cx.notify();
            }
        }
    }

    pub(super) fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let was_dial = self.dial_dragging;
        self.dial_dragging = false;
        if was_dial {
            self.popup.set_mouse_down(false);
            self.popup.cancel_swipe();
            crate::ui::set_swipe_drag_y(None);
            return;
        }
        self.popup.on_pointer_up(y, window, cx);
    }
}
