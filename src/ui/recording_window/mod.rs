mod controls;
mod render;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{Context, Subscription, Window};

use crate::recorder::{
    last_recording_path, load_saved_config, prompt_save_path, recording_status, save_recording_to,
    start_recording, stop_recording, MonitorInfo, RecorderConfig,
};
use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, ResizeAnimator};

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
        h += 4.0 * (RECORDING_LABEL_HEIGHT + 6.0 + RECORDING_CHIP_HEIGHT + RECORDING_GAP);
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
    pub(super) monitors: Vec<MonitorInfo>,
    pub(super) config: RecorderConfig,
    pub(super) is_recording: bool,
    pub(super) elapsed: Duration,
    pub(super) active_target_label: String,
    pub(super) last_path: Option<PathBuf>,
    pub(super) error_message: Option<String>,
    pub(super) busy: bool,
    pub(super) max_height: f32,
    pub(super) widget_height: f32,
    pub(super) resize: ResizeAnimator,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for RecordingWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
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
        let (is_recording, elapsed, active_target_label) = match recording_status() {
            Some((d, _, label)) => (true, d, label),
            None => (false, Duration::ZERO, String::new()),
        };

        let mut this = Self {
            monitors,
            config,
            is_recording,
            elapsed,
            active_target_label,
            last_path: last_recording_path(),
            error_message: None,
            busy: false,
            max_height,
            widget_height,
            resize: ResizeAnimator::default(),
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };
        this.popup.prepare(window, cx);
        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));
        if is_recording {
            this.spawn_status_ticker(cx);
        }
        this
    }

    pub fn is_open(&self) -> bool {
        !self.popup.is_closing()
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

    fn spawn_status_ticker(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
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
                            this.is_recording = false;
                            this.elapsed = Duration::ZERO;
                            this.last_path = last_recording_path();
                            cx.notify();
                            false
                        }
                    }
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    pub(super) fn toggle_recording(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error_message = None;
        if self.is_recording {
            self.busy = true;
            cx.notify();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let Some(tmp_path) = stop_recording()? else {
                            return Ok(None);
                        };
                        let default_name = tmp_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("recording.mp4")
                            .trim_start_matches("tybar_")
                            .to_string();
                        if let Some(chosen) = prompt_save_path(&default_name) {
                            Ok(Some(save_recording_to(&tmp_path, &chosen)?))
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
                            this.last_path = path.or_else(last_recording_path);
                        }
                        Err(e) => this.error_message = Some(e),
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            let cfg = self.config.clone();
            let is_region = cfg.target == "region";
            if is_region {
                self.busy = true;
            } else {
                self.busy = false;
                self.is_recording = true;
                self.elapsed = Duration::ZERO;
                self.active_target_label = cfg.target_label.clone();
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
                            }
                            this.spawn_status_ticker(cx);
                        }
                        Err(e) => {
                            this.is_recording = false;
                            this.elapsed = Duration::ZERO;
                            this.error_message = Some(e);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
