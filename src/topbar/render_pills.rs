use std::time::Duration;

use gpui::{prelude::*, px, svg, Animation, AnimationExt, AnyElement, Context, MouseButton};

use crate::config::ColorKey;
use crate::ui::time_window::stop_timer_sound;

use super::system::{spawn_detached, spawn_shell};
use super::TopBar;

impl TopBar {
    pub(super) fn render_updates(&self, cx: &mut Context<Self>) -> AnyElement {
        let updates_alerting = self.updates_state.lock().unwrap().needs_attention();
        let base = self
            .module_pill(
                "updates",
                Some(("icons/download.svg", crate::config::updates_rgb())),
                self.state.updates.to_string(),
                14.0,
                cx,
            )
            .gap(px(2.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.toggle_updates_widget(event, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("updates", event, cx);
                    spawn_detached("pamac-manager", &[]);
                }),
            );
        if updates_alerting {
            base.text_color(crate::config::danger_color())
                .with_animation(
                    "updates-confirm-alert",
                    Animation::new(Duration::from_millis(800)).repeat(),
                    |el, delta| {
                        let wave = (delta * std::f32::consts::TAU).sin().abs();
                        let alpha = ((0.18 + wave * 0.42).clamp(0.0, 1.0) * 255.0).round() as u8;
                        el.bg(crate::config::color_alpha(ColorKey::Danger, alpha))
                    },
                )
                .into_any_element()
        } else {
            base.into_any_element()
        }
    }

    pub(super) fn render_audio(&self, cx: &mut Context<Self>) -> AnyElement {
        let (vol_icon, vol_color) = if self.state.volume_muted {
            (
                "icons/audio-volume-muted.svg",
                crate::config::get_color(ColorKey::Danger) >> 8,
            )
        } else {
            ("icons/audio-volume-high.svg", crate::config::audio_rgb())
        };
        self.module_pill(
            "audio",
            Some((vol_icon, vol_color)),
            format!("{}%", self.state.volume_pct),
            14.0,
            cx,
        )
        .gap(px(2.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event, window, cx| this.toggle_sound_widget(event, window, cx)),
        )
        .into_any_element()
    }

    pub(super) fn render_bluetooth(&self, cx: &mut Context<Self>) -> AnyElement {
        self.module_pill(
            "bluetooth",
            Some(("icons/bluetooth.svg", crate::config::bluetooth_rgb())),
            self.state.bt_status.clone(),
            14.0,
            cx,
        )
        .gap(px(1.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event, window, cx| this.toggle_bluetooth_widget(event, window, cx)),
        )
        .into_any_element()
    }

    pub(super) fn render_battery(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state;
        let (bat_icon, bat_color) = if s.battery_charging || s.battery_plugged {
            (
                "icons/battery-charging.svg",
                crate::config::get_color(ColorKey::Success) >> 8,
            )
        } else if s.battery_pct <= 20 {
            (
                "icons/battery.svg",
                crate::config::get_color(ColorKey::Danger) >> 8,
            )
        } else if s.battery_pct <= 60 {
            (
                "icons/battery.svg",
                crate::config::get_color(ColorKey::Power) >> 8,
            )
        } else {
            (
                "icons/battery.svg",
                crate::config::get_color(ColorKey::Success) >> 8,
            )
        };
        self.module_pill(
            "battery",
            Some((bat_icon, bat_color)),
            format!("{}%", s.battery_pct),
            14.0,
            cx,
        )
        .text_color(crate::config::battery_color())
        .gap(px(4.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event, window, cx| this.toggle_battery_widget(event, window, cx)),
        )
        .into_any_element()
    }

    pub(super) fn render_clock(&self, cx: &mut Context<Self>) -> AnyElement {
        let clock_base = self
            .module_pill("clock", None, self.state.clock.clone(), 15.0, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.timer_alerting = false;
                    stop_timer_sound(&this.timer_sound_child);
                    this.toggle_time_widget(event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.timer_alerting = false;
                    stop_timer_sound(&this.timer_sound_child);
                    this.record_position("clock", event, cx);
                    spawn_detached("tytimers", &[]);
                }),
            );
        if self.timer_alerting {
            clock_base
                .text_color(crate::config::danger_color())
                .with_animation(
                    "clock-timer-alert",
                    Animation::new(Duration::from_millis(800)).repeat(),
                    |el, delta| {
                        let wave = (delta * std::f32::consts::TAU).sin().abs();
                        let alpha = ((0.18 + wave * 0.42).clamp(0.0, 1.0) * 255.0).round() as u8;
                        el.bg(crate::config::color_alpha(ColorKey::Danger, alpha))
                    },
                )
                .into_any_element()
        } else {
            clock_base
                .text_color(crate::config::time_text_color())
                .into_any_element()
        }
    }

    pub(super) fn render_exit(&self, cx: &mut Context<Self>) -> AnyElement {
        self.module_pill("exit", None, "", 16.0, cx)
            .justify_center()
            .px(px(0.))
            .py(px(0.))
            .size(px(24.))
            .mr(px(8.))
            .child(
                svg()
                    .path("icons/power.svg")
                    .size(px(15.))
                    .text_color(crate::config::power_button_color()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.toggle_power_widget(event, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("exit", event, cx);
                    spawn_shell("wlogout -l ~/.config/niri/wlogout-layout");
                }),
            )
            .into_any_element()
    }

    pub(super) fn render_quickfiles(&self, cx: &mut Context<Self>) -> AnyElement {
        let pill = self
            .module_pill(
                "quickfiles",
                Some(("icons/quickfiles.svg", crate::config::quickfiles_rgb())),
                "",
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.toggle_quickfiles(event, false, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| {
                    this.toggle_quickfiles(event, true, window, cx)
                }),
            );
        if self.quickfiles_shake_gen > 0 {
            pill.with_animation(
                ("quickfiles-shake", self.quickfiles_shake_gen),
                Animation::new(Duration::from_millis(800)),
                |el, delta| {
                    let shake_t = (delta * 800.0 / 520.0).min(1.0);
                    let offset =
                        (shake_t * 4.0 * std::f32::consts::TAU).sin() * (1.0 - shake_t) * 5.0;
                    let wave = (delta * 2.0 * std::f32::consts::TAU).sin().abs();
                    let alpha = ((0.18 + wave * 0.42).clamp(0.0, 1.0) * 255.0).round() as u8;
                    el.left(px(offset))
                        .bg(crate::config::color_alpha(ColorKey::Quickfiles, alpha))
                },
            )
            .into_any_element()
        } else {
            pill.into_any_element()
        }
    }

    pub(super) fn render_tool_pills(
        &self,
        elements: &mut std::collections::HashMap<&'static str, AnyElement>,
        cx: &mut Context<Self>,
    ) {
        elements.insert(
            "clipboard",
            self.module_pill(
                "clipboard",
                Some(("icons/clipboard.svg", crate::config::accent_rgb())),
                "",
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.toggle_clipboard_widget(event, cx)),
            )
            .into_any_element(),
        );
        let recording_active = crate::recorder::is_recording();
        let recording_icon_color = if recording_active {
            crate::config::get_color(ColorKey::Danger) >> 8
        } else {
            crate::config::accent_rgb()
        };
        elements.insert(
            "recording",
            self.module_pill(
                "recording",
                Some(("icons/camera-video.svg", recording_icon_color)),
                if recording_active { "REC" } else { "" },
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.toggle_recording_widget(event, cx)),
            )
            .into_any_element(),
        );
        elements.insert(
            "theme",
            self.module_pill(
                "theme",
                Some(("icons/settings.svg", crate::config::accent_rgb())),
                "",
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.toggle_theme_widget(event, window, cx)),
            )
            .into_any_element(),
        );
    }
}
