use std::time::Instant;

use gpui::{
    point, px, Context, DispatchPhase, Entity, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Render, Window, WindowHandle,
};

use super::{PopupKind, TopBar};

fn notify_handle<T: Render + 'static>(
    slot: &mut Option<WindowHandle<T>>,
    cx: &mut Context<TopBar>,
) -> bool {
    if let Some(h) = slot {
        if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
            return true;
        }
        *slot = None;
    }
    false
}

fn close_taken<T: Render + 'static>(
    slot: &mut Option<WindowHandle<T>>,
    cx: &mut Context<TopBar>,
    close: impl FnOnce(&mut T, &mut Window, &mut Context<T>),
) {
    if let Some(h) = slot.take() {
        let _ = h.update(cx, close);
    }
}

impl TopBar {
    pub(super) fn notify_swipe_widget(
        &mut self,
        target: PopupKind,
        cx: &mut Context<Self>,
    ) -> bool {
        match target {
            PopupKind::Network => notify_handle(&mut self.wifi_window, cx),
            PopupKind::Bluetooth => notify_handle(&mut self.bt_window, cx),
            PopupKind::Hardware => notify_handle(&mut self.hw_window, cx),
            PopupKind::Clock => notify_handle(&mut self.time_window, cx),
            PopupKind::Quickfiles => notify_handle(&mut self.quickfiles_window, cx),
            PopupKind::Updates => notify_handle(&mut self.updates_window, cx),
            PopupKind::Battery => notify_handle(&mut self.battery_window, cx),
            PopupKind::Theme => notify_handle(&mut self.theme_window, cx),
            PopupKind::Language => notify_handle(&mut self.language_window, cx),
            PopupKind::Exit => notify_handle(&mut self.power_window, cx),
            PopupKind::Audio => notify_handle(&mut self.sound_window, cx),
            PopupKind::Clipboard => self
                .clipboard_window
                .and_then(|h| {
                    h.update(cx, |w, _, cx| {
                        if w.is_open() {
                            cx.notify();
                        }
                        w.is_open()
                    })
                    .ok()
                })
                .unwrap_or(false),
            PopupKind::Recording => {
                if let Some(h) = &self.recording_window {
                    if h.update(cx, |w, _, cx| {
                        if w.is_open() {
                            cx.notify();
                        }
                        w.is_open()
                    })
                    .unwrap_or(false)
                    {
                        return true;
                    }
                    self.recording_window = None;
                }
                false
            }
            PopupKind::AppMenu => self
                .launcher_window
                .and_then(|h| {
                    h.update(cx, |w, _, cx| {
                        if w.is_open() {
                            cx.notify();
                        }
                        w.is_open()
                    })
                    .ok()
                })
                .unwrap_or(false),
        }
    }

    pub(super) fn close_swipe_widget(&mut self, target: PopupKind, cx: &mut Context<Self>) {
        match target {
            PopupKind::Network => close_taken(&mut self.wifi_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Bluetooth => close_taken(&mut self.bt_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Hardware => close_taken(&mut self.hw_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Clock => close_taken(&mut self.time_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Quickfiles => close_taken(&mut self.quickfiles_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Recording => close_taken(&mut self.recording_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Updates => close_taken(&mut self.updates_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Battery => close_taken(&mut self.battery_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Theme => close_taken(&mut self.theme_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Language => close_taken(&mut self.language_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Exit => close_taken(&mut self.power_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Audio => close_taken(&mut self.sound_window, cx, |w, win, cx| w.start_close(win, cx)),
            PopupKind::Clipboard => {
                if let Some(h) = self.clipboard_window {
                    let _ = h.update(cx, |w, win, cx| w.start_close(win, cx));
                }
            }
            PopupKind::AppMenu => {
                if let Some(h) = self.launcher_window {
                    let _ = h.update(cx, |w, win, cx| w.start_close(win, cx));
                }
            }
        }
    }

    pub(super) fn open_swipe_widget(
        &mut self,
        target: PopupKind,
        synth_event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.notify_swipe_widget(target, cx) {
            return;
        }
        match target {
            PopupKind::AppMenu => self.toggle_launcher_widget(cx),
            PopupKind::Language => self.toggle_language_widget(synth_event, cx),
            PopupKind::Network => self.toggle_wifi_widget(synth_event, window, cx),
            PopupKind::Bluetooth => self.toggle_bluetooth_widget(synth_event, window, cx),
            PopupKind::Hardware => self.toggle_hardware_widget(synth_event, cx),
            PopupKind::Clock => self.toggle_time_widget(synth_event, cx),
            PopupKind::Quickfiles => self.toggle_quickfiles(synth_event, false, window, cx),
            PopupKind::Clipboard => self.toggle_clipboard_widget(synth_event, cx),
            PopupKind::Recording => self.toggle_recording_widget(synth_event, cx),
            PopupKind::Updates => self.toggle_updates_widget(synth_event, cx),
            PopupKind::Battery => self.toggle_battery_widget(synth_event, window, cx),
            PopupKind::Theme => self.toggle_theme_widget(synth_event, window, cx),
            PopupKind::Exit => self.toggle_power_widget(synth_event, cx),
            PopupKind::Audio => self.toggle_sound_widget(synth_event, window, cx),
        }
    }

    pub(super) fn register_swipe_handlers(window: &mut Window, bar: Entity<Self>) {
        let entity = bar.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            let _ = entity.update(cx, |this, _| {
                this.swipe_start = Some((
                    event.position.x.as_f32(),
                    event.position.y.as_f32(),
                    Instant::now(),
                ));
                this.swipe_target = None;
            });
        });

        let entity = bar.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, event_window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            const SWIPE_THRESHOLD_PX: f32 = 10.0;
            let _ = entity.update(cx, |this, cx| {
                let y = event.position.y.as_f32();
                if event.pressed_button != Some(MouseButton::Left) {
                    if let Some(target) = this.swipe_target.take() {
                        crate::ui::set_swipe_drag_y(None);
                        this.notify_swipe_widget(target, cx);
                    }
                    this.swipe_start = None;
                    return;
                }
                let Some((start_x, start_y, _)) = this.swipe_start else { return };
                if let Some(target) = this.swipe_target {
                    crate::ui::set_swipe_drag_y(Some(y.max(0.0)));
                    this.notify_swipe_widget(target, cx);
                    return;
                }
                if y - start_y < SWIPE_THRESHOLD_PX {
                    return;
                }
                let closest = {
                    let bounds_map = this.pill_bounds.lock().ok();
                    PopupKind::ALL
                        .into_iter()
                        .filter_map(|kind| {
                            let center_x = bounds_map
                                .as_ref()
                                .and_then(|m| m.get(&kind))
                                .map(|b| b.origin.x.as_f32() + b.size.width.as_f32() / 2.0)
                                .or_else(|| this.positions.get(kind.id()).map(|p| p.click_x))?;
                            Some((kind, center_x, (center_x - start_x).abs()))
                        })
                        .min_by(|a, b| a.2.total_cmp(&b.2))
                };
                let Some((target, target_x, _)) = closest else {
                    this.swipe_start = None;
                    return;
                };
                this.launcher_click_armed = false;
                this.swipe_target = Some(target);
                crate::ui::set_swipe_drag_y(Some(y.max(0.0)));
                let synth_event = MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(target_x), px(start_y)),
                    modifiers: event.modifiers,
                    click_count: 1,
                    first_mouse: false,
                };
                this.open_swipe_widget(target, &synth_event, event_window, cx);
            });
        });

        let entity = bar;
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            let _ = entity.update(cx, |this, cx| {
                this.swipe_start = None;
                if let Some(target) = this.swipe_target.take() {
                    this.launcher_click_armed = false;
                    let last_y = crate::ui::get_swipe_drag_y().unwrap_or(0.0);
                    if last_y < 100.0 {
                        this.close_swipe_widget(target, cx);
                    } else {
                        crate::ui::set_swipe_drag_y(None);
                        this.notify_swipe_widget(target, cx);
                    }
                }
            });
        });
    }
}
