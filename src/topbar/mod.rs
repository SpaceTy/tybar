mod monitors;
mod niri_ipc;
mod polling;
mod popups_core;
mod popups_status;
mod popups_system;
mod popups_tools;
mod portals;
mod render;
mod render_left;
mod render_pills;
mod render_tray_hw;
mod state;
mod swipe;
mod system;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{
    div, prelude::*, px, rgb, rgba, svg, Bounds, Context, FontWeight, MouseDownEvent,
    SharedString, WindowHandle,
};

use crate::bluetooth::BluetoothService;
use crate::config::Config;
use crate::tray::TrayService;
use crate::ui::battery_window::BatteryWidget;
use crate::ui::clipboard_window::ClipboardWidget;
use crate::ui::hardware_window::{HardwareHistory, HardwareSnapshot, HardwareWidget};
use crate::ui::language_window::LanguageWidget;
use crate::ui::launcher_window::LauncherWidget;
use crate::ui::power_window::PowerWidget;
use crate::ui::quickfiles::Quickfiles;
use crate::ui::recording_window::RecordingWidget;
use crate::ui::sound_window::SoundWidget;
use crate::ui::theme_window::ThemeWindow;
use crate::ui::time_window::{TimeWidget, TimerState};
use crate::ui::tray_menu::TrayMenuPopup;
use crate::ui::updates_window::{UpdatesState, UpdatesWidget};
use crate::ui::wifi_window::WifiWidget;
use crate::ui::window::BluetoothWidget;
use crate::wifi::WifiService;

pub use system::build_bar_options;

use state::{
    track_pill_bounds, BarState, ElementPosition, PopupKind, WorkspaceInfo, BAR_HEIGHT,
};

pub struct TopBar {
    state: BarState,
    hardware_expanded: bool,
    hardware_closing: bool,
    hardware_anim_gen: u64,
    hardware_history: HardwareHistory,
    bar_width: f32,
    positions: HashMap<String, ElementPosition>,
    pill_bounds: Arc<Mutex<HashMap<PopupKind, Bounds<gpui::Pixels>>>>,
    prev_cpu: Option<(u64, u64)>,
    hovered: Option<String>,
    bt_window: Option<WindowHandle<BluetoothWidget>>,
    battery_window: Option<WindowHandle<BatteryWidget>>,
    theme_window: Option<WindowHandle<ThemeWindow>>,
    language_window: Option<WindowHandle<LanguageWidget>>,
    launcher_window: Option<WindowHandle<LauncherWidget>>,
    launcher_pending_toggle: Option<bool>,
    launcher_apps: Vec<Arc<crate::launcher::AppEntry>>,
    keyboard_layouts: Vec<String>,
    keyboard_layout_idx: usize,
    power_window: Option<WindowHandle<PowerWidget>>,
    sound_window: Option<WindowHandle<SoundWidget>>,
    quickfiles_window: Option<WindowHandle<Quickfiles>>,
    clipboard_window: Option<WindowHandle<ClipboardWidget>>,
    clipboard_pending_toggle: Option<bool>,
    clipboard_items: Vec<crate::clipboard::ClipboardEntry>,
    recording_window: Option<WindowHandle<RecordingWidget>>,
    recording_pending_toggle: Option<bool>,
    new_downloads: Arc<Mutex<HashSet<PathBuf>>>,
    quickfiles_shake_gen: u64,
    updates_window: Option<WindowHandle<UpdatesWidget>>,
    updates_state: Arc<Mutex<UpdatesState>>,
    hw_window: Option<WindowHandle<HardwareWidget>>,
    time_window: Option<WindowHandle<TimeWidget>>,
    timer_state: Arc<Mutex<TimerState>>,
    timer_alerting: bool,
    timer_sound_child: Arc<Mutex<Option<std::process::Child>>>,
    world_clock_tz: Arc<Mutex<String>>,
    tray_menu_window: Option<WindowHandle<TrayMenuPopup>>,
    bluetooth_service: Arc<Mutex<BluetoothService>>,
    tray_service: Option<Arc<TrayService>>,
    wifi_window: Option<WindowHandle<WifiWidget>>,
    wifi_service: Arc<Mutex<WifiService>>,
    swipe_start: Option<(f32, f32, Instant)>,
    swipe_target: Option<PopupKind>,
    launcher_click_armed: bool,
    config: Config,
}

impl TopBar {
    pub fn new(
        bar_width: f32,
        start: Instant,
        bluetooth_service: Arc<Mutex<BluetoothService>>,
        tray_service: Option<Arc<TrayService>>,
        config: Config,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_tray_items = tray_service.as_ref().map(|t| t.items()).unwrap_or_default();
        let bt_adapter_path = bluetooth_service
            .lock()
            .ok()
            .map(|s| s.adapter_object_path());
        let bt_status_service = bluetooth_service.clone();

        let this = Self {
            state: BarState {
                clock: crate::sysmon::read_local_clock(),
                tray_items: initial_tray_items,
                ..Default::default()
            },
            hardware_expanded: false,
            hardware_closing: false,
            hardware_anim_gen: 0,
            hardware_history: HardwareHistory::default(),
            bar_width,
            positions: HashMap::new(),
            pill_bounds: Arc::new(Mutex::new(HashMap::new())),
            prev_cpu: system::read_cpu_times(),
            hovered: None,
            bt_window: None,
            battery_window: None,
            theme_window: None,
            language_window: None,
            launcher_window: None,
            launcher_apps: Vec::new(),
            launcher_pending_toggle: None,
            keyboard_layouts: Vec::new(),
            keyboard_layout_idx: 0,
            power_window: None,
            sound_window: None,
            quickfiles_window: None,
            clipboard_window: None,
            clipboard_pending_toggle: None,
            clipboard_items: Vec::new(),
            recording_window: None,
            recording_pending_toggle: None,
            new_downloads: Arc::new(Mutex::new(HashSet::new())),
            quickfiles_shake_gen: 0,
            updates_window: None,
            updates_state: Arc::new(Mutex::new(UpdatesState::default())),
            hw_window: None,
            time_window: None,
            timer_state: Arc::new(Mutex::new(TimerState::default())),
            timer_alerting: false,
            timer_sound_child: Arc::new(Mutex::new(None)),
            world_clock_tz: Arc::new(Mutex::new(config.world_clock_tz.clone())),
            tray_menu_window: None,
            bluetooth_service,
            tray_service,
            wifi_window: None,
            wifi_service: Arc::new(Mutex::new(WifiService::new())),
            swipe_start: None,
            swipe_target: None,
            launcher_click_armed: false,
            config,
        };

        this.spawn_prewarms(cx);
        niri_ipc::spawn_niri_monitor(cx);
        niri_ipc::spawn_ipc_listener(cx);
        portals::spawn_portal_handlers(cx);
        this.spawn_event_monitors(bt_adapter_path, bt_status_service, cx);
        this.spawn_polling_loops(start, cx);
        this
    }

    fn record_position(
        &mut self,
        name: &str,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> ElementPosition {
        let click_x = event.position.x.as_f32();
        let pos = ElementPosition {
            name: name.to_string(),
            click_x,
            click_y: event.position.y.as_f32(),
            bar_width: self.bar_width,
            bar_height: BAR_HEIGHT,
            right_distance: (self.bar_width - click_x).max(0.0),
        };
        self.positions.insert(name.to_string(), pos.clone());
        let snapshot = self.positions.clone();
        cx.background_executor()
            .spawn(async move { system::write_positions_file(&snapshot) })
            .detach();
        pos
    }

    pub(super) fn hardware_snapshot(&self) -> HardwareSnapshot {
        HardwareSnapshot {
            cpu_pct: self.state.cpu_pct,
            mem_pct: self.state.mem_pct,
            disk_pct: self.state.disk_pct,
            power_watts: self.state.power_watts.clone(),
        }
    }

    pub(super) fn take_new_downloads(&self) -> HashSet<PathBuf> {
        self.new_downloads
            .lock()
            .map(|mut new_downloads| std::mem::take(&mut *new_downloads))
            .unwrap_or_default()
    }

    pub(super) fn module_pill(
        &self,
        id: &'static str,
        icon: Option<(&'static str, u32)>,
        label: impl Into<SharedString>,
        text_size: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let is_hovered = self.hovered.as_deref() == Some(id) && id != "appmenu";
        let bg = if is_hovered {
            crate::config::text_color_alpha(0x1a)
        } else {
            rgba(0x00000000)
        };
        let mut el = div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .px(px(5.))
            .py(px(1.))
            .rounded(px(15.))
            .cursor_pointer()
            .bg(bg)
            .text_size(px(text_size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(crate::config::text_color())
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let changed = if *hovered {
                    if this.hovered.as_deref() != Some(id) {
                        this.hovered = Some(id.to_string());
                        true
                    } else {
                        false
                    }
                } else if this.hovered.as_deref() == Some(id) {
                    this.hovered = None;
                    true
                } else {
                    false
                };
                if changed {
                    cx.notify();
                }
            }));

        if let Some((icon_path, icon_color)) = icon {
            el = el.child(
                svg()
                    .path(icon_path)
                    .size(px(15.))
                    .flex_none()
                    .text_color(rgb(icon_color)),
            );
        }

        let label_str: SharedString = label.into();
        if !label_str.is_empty() {
            el = el.child(label_str);
        }

        if let Some(kind) = PopupKind::from_id(id) {
            el = el
                .relative()
                .child(track_pill_bounds(kind, self.pill_bounds.clone()));
        }
        el
    }
}
