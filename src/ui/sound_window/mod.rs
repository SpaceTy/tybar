mod render;

use gpui::{Context, Subscription, Window};

use crate::audio::{AudioDevice, AudioService};
use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget, SliderCoalescer};

pub const SOUND_WIDGET_WIDTH: f32 = 350.0;
pub(super) const SOUND_PADDING: f32 = 8.0;
pub(super) const SOUND_GAP: f32 = 4.0;
pub(super) const SOUND_ROW_HEIGHT: f32 = 66.0;
pub(super) const SOUND_DIVIDER_HEIGHT: f32 = 1.0;
pub(super) const SOUND_SECTION_HEADER_HEIGHT: f32 = 24.0;
pub(super) const SOUND_DEVICE_ROW_HEIGHT: f32 = 32.0;
pub(super) const ROW_PADDING_X: f32 = 12.0;
pub(super) const ICON_BUTTON_SIZE: f32 = 32.0;
pub(super) const ROW_GAP: f32 = 10.0;

pub fn sound_widget_height(sink_count: usize, source_count: usize) -> f32 {
    let mut h = SOUND_PADDING * 2.0 + 2.0 * SOUND_ROW_HEIGHT + SOUND_GAP;
    if sink_count > 0 {
        h += SOUND_GAP
            + SOUND_DIVIDER_HEIGHT
            + SOUND_GAP
            + SOUND_SECTION_HEADER_HEIGHT
            + sink_count as f32 * SOUND_DEVICE_ROW_HEIGHT;
    }
    if source_count > 0 {
        h += SOUND_GAP
            + SOUND_DIVIDER_HEIGHT
            + SOUND_GAP
            + SOUND_SECTION_HEADER_HEIGHT
            + source_count as f32 * SOUND_DEVICE_ROW_HEIGHT;
    }
    h.round()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SliderKind {
    OutputVolume,
    InputVolume,
}

pub struct SoundWidget {
    pub(super) output_volume: f64,
    pub(super) output_muted: bool,
    pub(super) input_volume: f64,
    pub(super) input_muted: bool,
    output_slider: SliderCoalescer,
    input_slider: SliderCoalescer,
    pub(super) sinks: Vec<AudioDevice>,
    pub(super) sources: Vec<AudioDevice>,
    pub(super) dragging_slider: Option<SliderKind>,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for SoundWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl SoundWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        sinks: Vec<AudioDevice>,
        sources: Vec<AudioDevice>,
        initial_output_volume: f64,
        initial_output_muted: bool,
        corners: PopupCorners,
    ) -> Self {
        let mut this = Self {
            output_volume: initial_output_volume,
            output_muted: initial_output_muted,
            input_volume: 0.0,
            input_muted: false,
            output_slider: SliderCoalescer::new(),
            input_slider: SliderCoalescer::new(),
            sinks,
            sources,
            dragging_slider: None,
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };
        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));
        this.refresh_volumes(cx);
        this
    }

    fn refresh_volumes(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let (out_vol, out_mute, in_vol, in_mute) = cx
                .background_executor()
                .spawn(async move {
                    (
                        AudioService::get_sink_volume().ok(),
                        AudioService::get_sink_mute().ok(),
                        AudioService::get_source_volume().ok(),
                        AudioService::get_source_mute().ok(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = out_vol {
                    this.output_volume = v;
                }
                if let Some(m) = out_mute {
                    this.output_muted = m;
                }
                if let Some(v) = in_vol {
                    this.input_volume = v;
                }
                if let Some(m) = in_mute {
                    this.input_muted = m;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub(super) fn slider_x_bounds() -> (f32, f32) {
        const LEFT_CORNER_WIDTH: f32 = 36.0;
        let left = LEFT_CORNER_WIDTH + SOUND_PADDING + ROW_PADDING_X + ICON_BUTTON_SIZE + ROW_GAP;
        let right = LEFT_CORNER_WIDTH + SOUND_WIDGET_WIDTH - SOUND_PADDING - ROW_PADDING_X;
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
            SliderKind::OutputVolume => {
                let prev = self.output_volume.round() as i32;
                self.output_volume = clamped;
                prev
            }
            SliderKind::InputVolume => {
                let prev = self.input_volume.round() as i32;
                self.input_volume = clamped;
                prev
            }
        };
        cx.notify();
        if pct_int == prev_int {
            return;
        }
        let slider = match kind {
            SliderKind::OutputVolume => &self.output_slider,
            SliderKind::InputVolume => &self.input_slider,
        };
        slider.schedule(pct_int, cx, move |target| {
            let res = match kind {
                SliderKind::OutputVolume => AudioService::set_sink_volume(target as f64),
                SliderKind::InputVolume => AudioService::set_source_volume(target as f64),
            };
            if let Err(err) = res {
                eprintln!("Failed to set {kind:?}: {err:#}");
            }
        });
    }

    pub(super) fn toggle_output_mute(&mut self, cx: &mut Context<Self>) {
        let mute = !self.output_muted;
        self.output_muted = mute;
        cx.notify();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = AudioService::set_sink_mute(mute) {
                    eprintln!("Failed to set output mute: {err:#}");
                }
            })
            .detach();
    }

    pub(super) fn toggle_input_mute(&mut self, cx: &mut Context<Self>) {
        let mute = !self.input_muted;
        self.input_muted = mute;
        cx.notify();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = AudioService::set_source_mute(mute) {
                    eprintln!("Failed to set input mute: {err:#}");
                }
            })
            .detach();
    }

    pub(super) fn select_sink(&mut self, name: String, cx: &mut Context<Self>) {
        for sink in &mut self.sinks {
            sink.is_default = sink.name == name;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (out_vol, out_mute) = cx
                .background_executor()
                .spawn(async move {
                    if let Err(err) = AudioService::set_default_sink(&name) {
                        eprintln!("Failed to set default sink: {err:#}");
                    }
                    (
                        AudioService::get_sink_volume().ok(),
                        AudioService::get_sink_mute().ok(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = out_vol {
                    this.output_volume = v;
                }
                if let Some(m) = out_mute {
                    this.output_muted = m;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn select_source(&mut self, name: String, cx: &mut Context<Self>) {
        for source in &mut self.sources {
            source.is_default = source.name == name;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (in_vol, in_mute) = cx
                .background_executor()
                .spawn(async move {
                    if let Err(err) = AudioService::set_default_source(&name) {
                        eprintln!("Failed to set default source: {err:#}");
                    }
                    (
                        AudioService::get_source_volume().ok(),
                        AudioService::get_source_mute().ok(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = in_vol {
                    this.input_volume = v;
                }
                if let Some(m) = in_mute {
                    this.input_muted = m;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn finish_pointer(&mut self, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging_slider = None;
        self.popup.on_pointer_up(y, window, cx);
    }
}
