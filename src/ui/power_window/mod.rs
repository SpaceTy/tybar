mod render;

use std::process::Command;

use gpui::{Context, Subscription, Window};

use crate::brightness::BrightnessService;
use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, SliderCoalescer};

pub const POWER_WIDGET_WIDTH: f32 = 350.0;
pub(super) const POWER_PADDING: f32 = 8.0;
pub(super) const POWER_GAP: f32 = 4.0;
pub(super) const POWER_ROW_HEIGHT: f32 = 66.0;
pub(super) const DIVIDER_HEIGHT: f32 = 1.0;
pub(super) const ACTION_ROW_HEIGHT: f32 = 60.0;
pub(super) const ROW_PADDING_X: f32 = 12.0;
pub(super) const ICON_WIDTH: f32 = 24.0;
pub(super) const ROW_GAP: f32 = 12.0;

pub fn power_widget_height(has_kbd: bool) -> f32 {
    let slider_rows = if has_kbd { 2.0 } else { 1.0 };
    (POWER_PADDING * 2.0
        + slider_rows * POWER_ROW_HEIGHT
        + (slider_rows - 1.0) * POWER_GAP
        + POWER_GAP
        + DIVIDER_HEIGHT
        + POWER_GAP
        + ACTION_ROW_HEIGHT)
        .round()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SliderKind {
    ScreenBrightness,
    KbdBrightness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PowerAction {
    Logout,
    Reboot,
    SoftReboot,
    Shutdown,
}

impl PowerAction {
    pub(super) fn run(self) {
        let result = match self {
            PowerAction::Logout => {
                if let Ok(session_id) = std::env::var("XDG_SESSION_ID") {
                    Command::new("loginctl")
                        .args(["terminate-session", &session_id])
                        .spawn()
                } else if let Ok(user) = std::env::var("USER") {
                    Command::new("loginctl")
                        .args(["terminate-user", &user])
                        .spawn()
                } else {
                    Command::new("loginctl")
                        .args(["terminate-session", "self"])
                        .spawn()
                }
            }
            PowerAction::Reboot => Command::new("systemctl").arg("reboot").spawn(),
            PowerAction::SoftReboot => Command::new("systemctl").arg("soft-reboot").spawn(),
            PowerAction::Shutdown => Command::new("systemctl").arg("poweroff").spawn(),
        };
        if let Err(err) = result {
            eprintln!("Failed to execute power action {self:?}: {err}");
        }
    }
}

pub struct PowerWidget {
    pub(super) screen_brightness: f64,
    pub(super) kbd_brightness: f64,
    pub(super) has_kbd_brightness: bool,
    screen_slider: SliderCoalescer,
    kbd_slider: SliderCoalescer,
    pub(super) dragging_slider: Option<SliderKind>,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for PowerWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl PowerWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        corners: PopupCorners,
        has_kbd_brightness: bool,
    ) -> Self {
        let initial_screen = BrightnessService::get_screen_brightness().unwrap_or(0.0);
        let initial_kbd = if has_kbd_brightness {
            BrightnessService::get_kbd_brightness().unwrap_or(0.0)
        } else {
            0.0
        };
        let mut this = Self {
            screen_brightness: initial_screen,
            kbd_brightness: initial_kbd,
            has_kbd_brightness,
            screen_slider: SliderCoalescer::new(),
            kbd_slider: SliderCoalescer::new(),
            dragging_slider: None,
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };
        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));
        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub(super) fn slider_x_bounds() -> (f32, f32) {
        const LEFT_CORNER_WIDTH: f32 = 36.0;
        let left = LEFT_CORNER_WIDTH + POWER_PADDING + ROW_PADDING_X + ICON_WIDTH + ROW_GAP;
        let right = LEFT_CORNER_WIDTH + POWER_WIDGET_WIDTH - POWER_PADDING - ROW_PADDING_X;
        (left, right.max(left + 1.0))
    }

    pub(super) fn value_from_x(x: f32) -> f64 {
        let (left, right) = Self::slider_x_bounds();
        (((x - left) / (right - left)).clamp(0.0, 1.0) as f64) * 100.0
    }

    pub(super) fn set_slider_value(&mut self, kind: SliderKind, value: f64, cx: &mut Context<Self>) {
        let clamped = value.clamp(0.0, 100.0);
        let pct_int = clamped.round() as i32;
        let prev_int = match kind {
            SliderKind::ScreenBrightness => {
                let prev = self.screen_brightness.round() as i32;
                self.screen_brightness = clamped;
                prev
            }
            SliderKind::KbdBrightness => {
                let prev = self.kbd_brightness.round() as i32;
                self.kbd_brightness = clamped;
                prev
            }
        };
        cx.notify();
        if pct_int == prev_int {
            return;
        }
        let slider = match kind {
            SliderKind::ScreenBrightness => &self.screen_slider,
            SliderKind::KbdBrightness => &self.kbd_slider,
        };
        slider.schedule(pct_int, cx, move |target| {
            let res = match kind {
                SliderKind::ScreenBrightness => {
                    BrightnessService::set_screen_brightness(target as f64)
                }
                SliderKind::KbdBrightness => BrightnessService::set_kbd_brightness(target as f64),
            };
            if let Err(err) = res {
                eprintln!("Failed to set {kind:?}: {err:#}");
            }
        });
    }

    pub(super) fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging_slider = None;
        self.popup.on_pointer_up(y, window, cx);
    }
}
