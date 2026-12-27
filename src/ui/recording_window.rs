use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, px, size, svg, Context, FontWeight, MouseButton, Render, Subscription, Window,
};

use crate::recorder::{
    format_duration, last_recording_path, load_saved_config, open_recordings_dir,
    prompt_save_path, recording_status, save_config, save_recording_to, start_recording,
    stop_recording, MonitorInfo, RecorderConfig,
};
use crate::ui::popup::{PopupCorners, PopupLifecycle};

pub const RECORDING_WIDGET_WIDTH: f32 = 300.0;
pub const RECORDING_PADDING: f32 = 14.0;
pub const RECORDING_HEADER_HEIGHT: f32 = 28.0;
pub const RECORDING_GAP: f32 = 10.0;
pub const RECORDING_DIVIDER_HEIGHT: f32 = 1.0;
pub const RECORDING_STATUS_HEIGHT: f32 = 36.0;
pub const RECORDING_LABEL_HEIGHT: f32 = 16.0;
pub const RECORDING_CHIP_HEIGHT: f32 = 28.0;
pub const RECORDING_BUTTON_HEIGHT: f32 = 36.0;
pub const RECORDING_FOOTER_HEIGHT: f32 = 18.0;

const FPS_OPTIONS: [u32; 3] = [30, 60, 120];
const QUALITY_OPTIONS: [(&str, &str); 4] = [
    ("medium", "Med"),
    ("high", "High"),
    ("very_high", "V.High"),
    ("ultra", "Ultra"),
];

pub fn recording_widget_height(
    is_recording: bool,
    has_error: bool,
    has_last: bool,
    max_height: f32,
) -> f32 {
    let mut h = RECORDING_PADDING * 2.0
        + RECORDING_HEADER_HEIGHT
        + RECORDING_GAP
        + RECORDING_DIVIDER_HEIGHT
        + RECORDING_GAP;

    if is_recording {
        h += RECORDING_STATUS_HEIGHT + RECORDING_GAP;
    } else {
        // Source label + chips
        h += RECORDING_LABEL_HEIGHT + 6.0 + RECORDING_CHIP_HEIGHT + RECORDING_GAP;
        // FPS label + chips
        h += RECORDING_LABEL_HEIGHT + 6.0 + RECORDING_CHIP_HEIGHT + RECORDING_GAP;
        // Quality label + chips
        h += RECORDING_LABEL_HEIGHT + 6.0 + RECORDING_CHIP_HEIGHT + RECORDING_GAP;
        // Toggles label + chips
        h += RECORDING_LABEL_HEIGHT + 6.0 + RECORDING_CHIP_HEIGHT + RECORDING_GAP;
    }

    if has_error {
        h += RECORDING_FOOTER_HEIGHT + RECORDING_GAP;
    }

    h += RECORDING_BUTTON_HEIGHT;

    if has_last && !is_recording {
        h += RECORDING_GAP + RECORDING_FOOTER_HEIGHT;
    }

    h.min(max_height).round()
}

pub struct RecordingWidget {
    monitors: Vec<MonitorInfo>,
    config: RecorderConfig,
    is_recording: bool,
    elapsed: Duration,
    active_target_label: String,
    last_path: Option<PathBuf>,
    error_message: Option<String>,
    busy: bool,
    max_height: f32,
    widget_height: f32,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl RecordingWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        monitors: Vec<MonitorInfo>,
        widget_height: f32,
        max_height: f32,
        corners: PopupCorners,
    ) -> Self {
        let mut config = load_saved_config();
        if config.target.is_empty() {
            if let Some(first) = monitors.first() {
                config.target = first.id.clone();
                config.target_label = first.id.clone();
            } else {
                config.target = "region".to_string();
                config.target_label = "Region".to_string();
            }
        }

        let status = recording_status();
        let (is_recording, elapsed, active_target_label) = match status {
            Some((d, _path, label)) => (true, d, label),
            None => (false, Duration::ZERO, String::new()),
        };

        let last_path = last_recording_path();

        let mut this = Self {
            monitors,
            config,
            is_recording,
            elapsed,
            active_target_label,
            last_path,
            error_message: None,
            busy: false,
            max_height,
            widget_height,
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        if is_recording {
            this.spawn_status_ticker(window.window_handle(), cx);
        }

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub fn set_monitors(&mut self, monitors: Vec<MonitorInfo>, cx: &mut Context<Self>) {
        if self.config.target.is_empty() {
            if let Some(first) = monitors.first() {
                self.config.target = first.id.clone();
                self.config.target_label = first.id.clone();
            }
        }
        self.monitors = monitors;
        cx.notify();
    }

    fn spawn_status_ticker(&self, win_handle: gpui::AnyWindowHandle, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if this.popup.is_closing() {
                            return false;
                        }
                        match recording_status() {
                            Some((d, _, label)) => {
                                this.is_recording = true;
                                this.elapsed = d;
                                this.active_target_label = label;
                                cx.notify();
                                true
                            }
                            None => {
                                let was = this.is_recording;
                                this.is_recording = false;
                                this.elapsed = Duration::ZERO;
                                this.last_path = last_recording_path();
                                if was {
                                    let _ = win_handle.update(cx, |_, window, _cx| {
                                        this.sync_height(window);
                                    });
                                }
                                cx.notify();
                                false
                            }
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn sync_height(&mut self, window: &mut Window) {
        if self.popup.is_closing() {
            return;
        }
        let target_h = recording_widget_height(
            self.is_recording,
            self.error_message.is_some(),
            self.last_path.is_some(),
            self.max_height,
        );
        if (target_h - self.widget_height).abs() > 0.5 {
            self.widget_height = target_h;
            let extra_w = self.popup.corners.extra_width();
            window.resize(size(px(RECORDING_WIDGET_WIDTH + extra_w), px(target_h)));
        }
    }

    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error_message = None;
        if self.is_recording {
            self.busy = true;
            cx.notify();
            let win_handle = window.window_handle();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let tmp_opt = stop_recording()?;
                        let Some(tmp_path) = tmp_opt else {
                            return Ok(None);
                        };
                        let default_name = tmp_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("recording.mp4")
                            .trim_start_matches("tybar_")
                            .to_string();
                        if let Some(chosen) = prompt_save_path(&default_name) {
                            let saved = save_recording_to(&tmp_path, &chosen)?;
                            Ok(Some(saved))
                        } else {
                            Ok(Some(tmp_path))
                        }
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match res {
                        Ok(path) => {
                            this.is_recording = false;
                            this.elapsed = Duration::ZERO;
                            if path.is_some() {
                                this.last_path = path;
                            } else {
                                this.last_path = last_recording_path();
                            }
                        }
                        Err(e) => {
                            this.error_message = Some(e);
                        }
                    }
                    let _ = win_handle.update(cx, |_, window, _cx| {
                        this.sync_height(window);
                    });
                    cx.notify();
                });
            })
            .detach();
        } else {
            let cfg = self.config.clone();
            let is_region = cfg.target == "region";
            let win_handle = window.window_handle();
            if is_region {
                self.busy = true;
            } else {
                // Switch to recording mode immediately for non-region targets;
                // roll back if gpu-screen-recorder fails to spawn.
                self.busy = false;
                self.is_recording = true;
                self.elapsed = Duration::ZERO;
                self.active_target_label = cfg.target_label.clone();
                self.sync_height(window);
            }
            cx.notify();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { start_recording(&cfg) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match res {
                        Ok(_) => {
                            if is_region {
                                this.is_recording = true;
                                this.elapsed = Duration::ZERO;
                                this.active_target_label = this.config.target_label.clone();
                                let _ = win_handle.update(cx, |_, window, _cx| {
                                    this.sync_height(window);
                                });
                            }
                            this.spawn_status_ticker(win_handle, cx);
                        }
                        Err(e) => {
                            this.is_recording = false;
                            this.elapsed = Duration::ZERO;
                            this.error_message = Some(e);
                            let _ = win_handle.update(cx, |_, window, _cx| {
                                this.sync_height(window);
                            });
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn chip(
        &self,
        id: impl Into<gpui::ElementId>,
        label: String,
        active: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let bg = if active {
            crate::config::accent_color_alpha(0x22)
        } else {
            crate::config::text_color_alpha(0x0d)
        };
        let border = if active {
            crate::config::accent_color_alpha(0x99)
        } else {
            crate::config::text_color_alpha(0x1c)
        };
        let fg = if active {
            crate::config::text_color()
        } else {
            crate::config::text_color_alpha(0xb8)
        };

        div()
            .id(id)
            .flex_1()
            .h(px(RECORDING_CHIP_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(11.5))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg)
            .cursor_pointer()
            .hover(|s| s.bg(crate::config::text_color_alpha(0x18)))
            .child(label)
    }

    fn section_label(&self, text: &'static str) -> impl IntoElement {
        div()
            .h(px(RECORDING_LABEL_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(crate::config::text_color_alpha(0x8c))
            .child(text)
    }
}

impl Render for RecordingWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let widget_height = self.widget_height;

        let header = div()
            .h(px(RECORDING_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        svg()
                            .path("icons/camera-video.svg")
                            .size(px(16.0))
                            .text_color(if self.is_recording {
                                crate::config::danger_color()
                            } else {
                                crate::config::accent_color()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color())
                            .child("Screen Recorder"),
                    ),
            )
            .child(
                div()
                    .id("recording-open-folder")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .text_size(px(11.0))
                    .text_color(crate::config::text_color_alpha(0xb3))
                    .cursor_pointer()
                    .hover(|s| s.bg(crate::config::text_color_alpha(0x18)))
                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                        open_recordings_dir();
                    })
                    .child("Folder"),
            );

        let divider = div()
            .h(px(RECORDING_DIVIDER_HEIGHT))
            .flex_none()
            .w_full()
            .bg(crate::config::text_color_alpha(0x1a));

        let mut content = div()
            .flex()
            .flex_col()
            .w_full()
            .h(px(widget_height))
            .p(px(RECORDING_PADDING))
            .gap(px(RECORDING_GAP))
            .bg(crate::config::background_color())
            .child(header)
            .child(divider);

        content = self.popup.corners.apply_bottom_rounding(content);

        if self.is_recording {
            let status_bar = div()
                .h(px(RECORDING_STATUS_HEIGHT))
                .flex_none()
                .w_full()
                .px(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(crate::config::danger_color())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(crate::config::danger_color()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(crate::config::text_color())
                                .child(format!("Recording {}", self.active_target_label)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(crate::config::danger_color())
                        .child(format_duration(self.elapsed)),
                );
            content = content.child(status_bar);
        } else {
            // Source row
            let mut source_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(RECORDING_CHIP_HEIGHT))
                .flex_none();
            for (idx, mon) in self.monitors.iter().take(2).enumerate() {
                let id = mon.id.clone();
                let active = self.config.target == id;
                let chip = self
                    .chip(("rec-src", idx), id.clone(), active)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.config.target = id.clone();
                            this.config.target_label = id.clone();
                            save_config(&this.config);
                            cx.notify();
                        }),
                    );
                source_row = source_row.child(chip);
            }
            let region_active = self.config.target == "region";
            source_row = source_row.child(
                self.chip("rec-src-region", "Region".to_string(), region_active)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.config.target = "region".to_string();
                            this.config.target_label = "Region".to_string();
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
            );
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_none()
                    .child(self.section_label("SOURCE"))
                    .child(source_row),
            );

            // FPS row
            let mut fps_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(RECORDING_CHIP_HEIGHT))
                .flex_none();
            for fps in FPS_OPTIONS {
                let active = self.config.fps == fps;
                fps_row = fps_row.child(
                    self.chip(("rec-fps", fps as usize), format!("{fps} fps"), active)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.config.fps = fps;
                                save_config(&this.config);
                                cx.notify();
                            }),
                        ),
                );
            }
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_none()
                    .child(self.section_label("FRAME RATE"))
                    .child(fps_row),
            );

            // Quality row
            let mut quality_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(RECORDING_CHIP_HEIGHT))
                .flex_none();
            for (idx, (val, label)) in QUALITY_OPTIONS.iter().enumerate() {
                let active = self.config.quality == *val;
                let val_str = (*val).to_string();
                quality_row = quality_row.child(
                    self.chip(("rec-qual", idx), (*label).to_string(), active)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.config.quality = val_str.clone();
                                save_config(&this.config);
                                cx.notify();
                            }),
                        ),
                );
            }
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_none()
                    .child(self.section_label("QUALITY"))
                    .child(quality_row),
            );

            // Audio & cursor toggles row
            let toggles_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(RECORDING_CHIP_HEIGHT))
                .flex_none()
                .child(
                    self.chip(
                        "rec-sys-audio",
                        "System".to_string(),
                        self.config.record_system_audio,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.config.record_system_audio = !this.config.record_system_audio;
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    self.chip("rec-mic", "Mic".to_string(), self.config.record_mic)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.config.record_mic = !this.config.record_mic;
                                save_config(&this.config);
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    self.chip(
                        "rec-cursor",
                        "Cursor".to_string(),
                        self.config.include_cursor,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.config.include_cursor = !this.config.include_cursor;
                            save_config(&this.config);
                            cx.notify();
                        }),
                    ),
                );
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_none()
                    .child(self.section_label("AUDIO & CURSOR"))
                    .child(toggles_row),
            );
        }

        if let Some(err) = &self.error_message {
            content = content.child(
                div()
                    .h(px(RECORDING_FOOTER_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .text_color(crate::config::danger_color())
                    .overflow_hidden()
                    .child(err.clone()),
            );
        }

        let button_bg = if self.is_recording {
            crate::config::danger_color()
        } else {
            crate::config::accent_color()
        };
        let button_label = if self.busy {
            if self.is_recording {
                "Stopping..."
            } else {
                "Starting..."
            }
        } else if self.is_recording {
            "Stop Recording"
        } else {
            "Start Recording"
        };

        let action_button = div()
            .id("recording-toggle-btn")
            .h(px(RECORDING_BUTTON_HEIGHT))
            .flex_none()
            .w_full()
            .rounded(px(10.0))
            .bg(button_bg)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(crate::config::background_color())
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.toggle_recording(window, cx);
                }),
            )
            .child(button_label);
        content = content.child(action_button);

        if !self.is_recording {
            if let Some(path) = &self.last_path {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("saved");
                content = content.child(
                    div()
                        .h(px(RECORDING_FOOTER_HEIGHT))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .text_color(crate::config::text_color_alpha(0x8c))
                        .child(format!("Saved: {name}")),
                );
            }
        }

        let panel = PopupLifecycle::attach_swipe_handlers(
            content.id("recording-panel"),
            cx,
            |w| &mut w.popup,
        );
        self.popup
            .wrap_panel("recording-widget", widget_height, panel)
    }
}
