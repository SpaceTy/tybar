mod actions;
mod aps;
mod render;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Context, FontWeight, Subscription, Window};

use crate::ui::popup::{
    format_elapsed, measure_text_width, PopupCorners, PopupLifecycle, PopupWidget,
    ProgressAnimator, ResizeAnimator,
};
use crate::wifi::{WifiNetwork, WifiService};

pub const WIFI_PADDING: f32 = 8.0;
pub const WIFI_HEADER_ROW_HEIGHT: f32 = 36.0;
pub const WIFI_GAP: f32 = 4.0;
pub const WIFI_DIVIDER_HEIGHT: f32 = 1.0;
pub const WIFI_EMPTY_HEIGHT: f32 = 36.0;
pub const WIFI_ROW_HEIGHT: f32 = 50.0;
pub const AP_RESERVE: f32 = 340. + 24. + WIFI_DIVIDER_HEIGHT;

pub fn wifi_widget_height(network_count: usize, max_height: f32) -> f32 {
    let base_height =
        WIFI_PADDING * 2.0 + WIFI_HEADER_ROW_HEIGHT + WIFI_GAP + WIFI_DIVIDER_HEIGHT + WIFI_GAP;
    let content = if network_count == 0 {
        WIFI_EMPTY_HEIGHT
    } else {
        network_count as f32 * WIFI_ROW_HEIGHT
    };
    (base_height + content).min(max_height).round()
}

pub fn wifi_widget_width(networks: &[WifiNetwork], window: &Window) -> f32 {
    const MIN_WIDTH: f32 = 160.0;
    const MAX_WIDTH: f32 = 420.0;
    const ROW_CHROME: f32 = 122.0;

    let max_row = networks
        .iter()
        .map(|n| {
            let ssid_w = measure_text_width(&n.ssid, 14.0, FontWeight::BOLD, window);
            let subtitle = format!("{}% • {}", n.signal, n.security);
            let subtitle_w = measure_text_width(&subtitle, 12.0, FontWeight::NORMAL, window);
            ROW_CHROME + ssid_w.max(subtitle_w)
        })
        .fold(MIN_WIDTH, f32::max);

    max_row.clamp(MIN_WIDTH, MAX_WIDTH).ceil()
}

pub struct WifiWidget {
    pub(super) reveal: ProgressAnimator,
    pub(super) shown_ssid: Option<String>,
    pub(super) panel_width: f32,
    pub(super) input_size: Option<(f32, f32)>,
    pub(super) wifi_service: Arc<Mutex<WifiService>>,
    pub(super) enabled: bool,
    pub(super) networks: Vec<WifiNetwork>,
    pub(super) expanded: Option<String>,
    pub(super) applying: bool,
    pub(super) failed: bool,
    pub(super) main_width: f32,
    pub(super) refreshing: bool,
    pub(super) refresh_gen: u64,
    pub(super) last_updated: Instant,
    pub(super) last_elapsed_label: String,
    pub(super) cached_target_size: Option<(f32, f32)>,
    pub(super) resize_anim: ResizeAnimator,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for WifiWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl WifiWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        wifi_service: Arc<Mutex<WifiService>>,
        enabled: bool,
        networks: Vec<WifiNetwork>,
        corners: PopupCorners,
    ) -> Self {
        let mut this = Self {
            wifi_service,
            enabled,
            networks,
            expanded: None,
            reveal: ProgressAnimator::default(),
            shown_ssid: None,
            panel_width: 0.,
            input_size: None,
            applying: false,
            failed: false,
            main_width: 0.,
            refreshing: false,
            refresh_gen: 0,
            last_updated: Instant::now(),
            last_elapsed_label: "0".to_string(),
            cached_target_size: None,
            resize_anim: ResizeAnimator::default(),
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));

        if this.enabled {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| this.refresh_networks(cx));
            })
            .detach();
        }

        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let keep_going = this
                .update(cx, |this, cx| {
                    if this.popup.is_closing() {
                        return false;
                    }
                    if !this.refreshing {
                        let label = format_elapsed(this.last_updated);
                        if label != this.last_elapsed_label {
                            this.last_elapsed_label = label;
                            cx.notify();
                        }
                    }
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }
}
