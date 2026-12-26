use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    div, img, layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    point, prelude::*, px, rgb, rgba, svg, Animation,
    AnimationExt, App, AppContext, Bounds, Context, FontWeight, MouseButton, MouseDownEvent,
    ScrollEvent, SharedString, Size, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions,
};
use serde::Serialize;

use crate::bluetooth::BluetoothService;
use crate::config::Config;
use crate::tray::{TrayItem, TrayMenu, TrayService};
use crate::ui::battery_window::{BatteryWidget, BATTERY_WIDGET_WIDTH};
use crate::ui::language_window::{language_widget_width, LanguageWidget};
use crate::ui::launcher_window::LauncherWidget;
use crate::ui::power_window::{PowerWidget, POWER_WIDGET_WIDTH};
use crate::ui::sound_window::{SoundWidget, SOUND_WIDGET_WIDTH};
use crate::ui::hardware_window::{
    HardwareHistory, HardwareSnapshot, HardwareWidget, HARDWARE_WIDGET_WIDTH,
};
use crate::ui::time_window::{
    spawn_timer_sound_loop, stop_timer_sound, TimeWidget, TimerState, TIME_WIDGET_WIDTH,
};
use crate::ui::updates_window::{UpdatesState, UpdatesWidget, UPDATES_WIDGET_WIDTH};
use crate::ui::wifi_window::WifiWidget;
use crate::ui::window::BluetoothWidget;
use crate::ui::{
    close_ease, macos_swipe_ease, wrap_widget_animation_with_corners, WIDGET_CLOSE_DURATION,
};
use crate::wifi::WifiService;

const BAR_HEIGHT: f32 = 28.0;

/// Single source of truth for popup widgets that participate in topbar
/// swipe-down opening and pill-bounds tracking. When adding a new popup widget,
/// add its module id here and wire its window handle into `notify_swipe_widget`,
/// `close_swipe_widget`, and the `match target` dispatch below.
const SWIPEABLE_WIDGETS: &[&str] = &[
    "appmenu",
    "language",
    "network",
    "bluetooth",
    "hardware",
    "clock",
    "updates",
    "audio",
    "battery",
    "exit",
];

#[derive(Debug, Clone, Serialize)]
struct ElementPosition {
    name: String,
    click_x: f32,
    click_y: f32,
    bar_width: f32,
    bar_height: f32,
    right_distance: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WorkspaceInfo {
    idx: u64,
    is_focused: bool,
    is_urgent: bool,
    has_windows: bool,
}

#[derive(Debug, Clone, Default)]
struct BarState {
    workspaces: Vec<WorkspaceInfo>,
    language: String,
    network: String,
    network_connected: bool,
    network_signal: Option<u32>,
    updates: u32,
    volume_pct: u32,
    volume_muted: bool,
    bt_status: String,
    battery_pct: u32,
    battery_charging: bool,
    battery_plugged: bool,
    cpu_pct: u32,
    mem_pct: u32,
    disk_pct: u32,
    power_watts: String,
    clock: String,
    tray_items: Vec<TrayItem>,
}

pub struct TopBar {
    state: BarState,
    hardware_expanded: bool,
    hardware_closing: bool,
    hardware_anim_gen: u64,
    hardware_history: HardwareHistory,
    bar_width: f32,
    positions: HashMap<String, ElementPosition>,
    pill_bounds: Arc<Mutex<HashMap<&'static str, Bounds<gpui::Pixels>>>>,
    prev_cpu: Option<(u64, u64)>,
    hovered: Option<String>,
    bt_window: Option<WindowHandle<BluetoothWidget>>,
    battery_window: Option<WindowHandle<BatteryWidget>>,
    language_window: Option<WindowHandle<LanguageWidget>>,
    launcher_window: Option<WindowHandle<LauncherWidget>>,
    launcher_apps: Vec<crate::launcher::AppEntry>,
    power_window: Option<WindowHandle<PowerWidget>>,
    sound_window: Option<WindowHandle<SoundWidget>>,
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
    swipe_target: Option<&'static str>,
    swipe_suppressed_click: bool,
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
        let this = Self {
            state: BarState {
                clock: read_clock(),
                ..Default::default()
            },
            hardware_expanded: false,
            hardware_closing: false,
            hardware_anim_gen: 0,
            hardware_history: HardwareHistory::default(),
            bar_width,
            positions: HashMap::new(),
            pill_bounds: Arc::new(Mutex::new(HashMap::new())),
            prev_cpu: read_cpu_times(),
            hovered: None,
            bt_window: None,
            battery_window: None,
            language_window: None,
            launcher_window: None,
            launcher_apps: Vec::new(),
            power_window: None,
            sound_window: None,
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
            swipe_suppressed_click: false,
            config,
        };

        // Instant niri keyboard layout and workspace updates via event-stream
        {
            enum NiriEvent {
                Language(String, usize),
                Workspaces(Vec<WorkspaceInfo>),
            }
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<NiriEvent>();
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader};
                let mut child = match niri_cmd()
                    .args(["msg", "--json", "event-stream"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(c) => c,
                    Err(_) => return,
                };
                let Some(stdout) = child.stdout.take() else {
                    return;
                };
                let mut names: Vec<String> = Vec::new();
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) else {
                        continue;
                    };
                    if let Some(kl) = val
                        .get("KeyboardLayoutsChanged")
                        .and_then(|v| v.get("keyboard_layouts"))
                    {
                        names = kl
                            .get("names")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let idx = kl
                            .get("current_idx")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0) as usize;
                        if let Some(name) = names.get(idx) {
                            if tx
                                .unbounded_send(NiriEvent::Language(layout_name_to_flag(name), idx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    } else if let Some(idx) = val
                        .get("KeyboardLayoutSwitched")
                        .and_then(|v| v.get("idx"))
                        .and_then(|v| v.as_u64())
                    {
                        let idx = idx as usize;
                        if let Some(name) = names.get(idx) {
                            let blocked = crate::language::load_blocked_languages();
                            if blocked.contains(name) {
                                let state = crate::language::KeyboardLayoutState {
                                    names: names.clone(),
                                    current_idx: idx,
                                };
                                if let Some(next_idx) =
                                    crate::language::find_next_unblocked(&state, &blocked, true)
                                {
                                    if next_idx != idx {
                                        crate::language::switch_to_layout_index(next_idx);
                                        continue;
                                    }
                                }
                            }
                            if tx
                                .unbounded_send(NiriEvent::Language(layout_name_to_flag(name), idx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    } else if let Some(arr) = val
                        .get("WorkspacesChanged")
                        .and_then(|v| v.get("workspaces"))
                        .and_then(|v| v.as_array())
                    {
                        if tx
                            .unbounded_send(NiriEvent::Workspaces(parse_niri_workspaces(arr)))
                            .is_err()
                        {
                            break;
                        }
                    } else if val.get("WorkspaceActivated").is_some()
                        || val.get("WorkspaceActiveWindowChanged").is_some()
                        || val.get("WorkspaceUrgencyChanged").is_some()
                    {
                        if tx
                            .unbounded_send(NiriEvent::Workspaces(read_niri_workspaces()))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                let _ = child.kill();
            });

            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some(event) = rx.next().await {
                    let ok = this
                        .update(cx, |this, cx| match event {
                            NiriEvent::Language(flag, idx) => {
                                if this.state.language != flag {
                                    this.state.language = flag;
                                    cx.notify();
                                }
                                if let Some(handle) = &this.language_window {
                                    if handle
                                        .update(cx, |w, _, cx| {
                                            w.set_current_idx(idx, cx);
                                        })
                                        .is_err()
                                    {
                                        this.language_window = None;
                                    }
                                }
                            }
                            NiriEvent::Workspaces(workspaces) => {
                                if this.state.workspaces != workspaces {
                                    this.state.workspaces = workspaces;
                                    cx.notify();
                                }
                            }
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            })
            .detach();
        }

        // Instant volume updates via `pactl subscribe`
        {
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<(u32, bool)>();
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader};
                let mut child = match Command::new("pactl")
                    .arg("subscribe")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(c) => c,
                    Err(_) => return,
                };
                let Some(stdout) = child.stdout.take() else {
                    return;
                };
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if line.contains("on sink ") || line.contains("on server") {
                        let vol = read_volume();
                        if tx.unbounded_send(vol).is_err() {
                            break;
                        }
                    }
                }
                let _ = child.kill();
            });

            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some((vol, muted)) = rx.next().await {
                    let ok = this
                        .update(cx, |this, cx| {
                            if this.state.volume_pct != vol || this.state.volume_muted != muted {
                                this.state.volume_pct = vol;
                                this.state.volume_muted = muted;
                                cx.notify();
                            }
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            })
            .detach();
        }

        // Fast poll (1s, immediate first run): clock, niri workspaces/layout, volume, cpu/mem
        let initial_prev_cpu = this.prev_cpu;
        cx.spawn(async move |this, cx| {
            let mut prev_cpu = initial_prev_cpu;
            let mut first = true;
            loop {
                let poll_start = Instant::now();
                let (clock, workspaces, language, (vol, muted), cpu_pct, mem_pct, next_prev) = cx
                    .background_executor()
                    .spawn(async move {
                        let clock = read_clock();
                        let workspaces = read_niri_workspaces();
                        let language = read_niri_language();
                        let vol = read_volume();
                        let mut p = prev_cpu;
                        let cpu_pct = read_cpu_usage(&mut p);
                        let mem_pct = read_mem_usage();
                        (clock, workspaces, language, vol, cpu_pct, mem_pct, p)
                    })
                    .await;
                if first {
                    println!(
                        "[SPEED] first fast poll took {:.2?} (t+{:.2?})",
                        poll_start.elapsed(),
                        start.elapsed()
                    );
                    first = false;
                }
                prev_cpu = next_prev;
                let ok = this
                    .update(cx, |this, cx| {
                        this.state.clock = clock;
                        let timer_finished = this
                            .timer_state
                            .lock()
                            .map(|mut timer| timer.tick())
                            .unwrap_or(false);
                        if timer_finished {
                            stop_timer_sound(&this.timer_sound_child);
                            if let Some(child) =
                                spawn_timer_sound_loop(&this.config.timer_sound)
                            {
                                if let Ok(mut guard) = this.timer_sound_child.lock() {
                                    *guard = Some(child);
                                }
                            }
                            this.timer_alerting = true;
                            this.open_time_widget_pinned(cx);
                        }
                        this.state.workspaces = workspaces;
                        this.state.language = language;
                        this.state.volume_pct = vol;
                        this.state.volume_muted = muted;
                        this.state.cpu_pct = cpu_pct;
                        this.state.mem_pct = mem_pct;
                        this.hardware_history.push(
                            cpu_pct,
                            mem_pct,
                            &this.state.power_watts,
                        );
                        if let Some(handle) = &this.hw_window {
                            let snapshot = this.hardware_snapshot();
                            let history = this.hardware_history.clone();
                            let _ = handle.update(cx, |w, _, cx| {
                                w.update_stats(snapshot, history, cx);
                            });
                        }
                        this.prev_cpu = prev_cpu;
                        if let Some(tray) = &this.tray_service {
                            this.state.tray_items = tray.items();
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !ok {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
            }
        })
        .detach();

        // Medium poll (5s, immediate first run): network, battery, power, disk, bluetooth
        cx.spawn(async move |this, cx| {
            let mut first = true;
            loop {
                let poll_start = Instant::now();
                let ((net, connected, signal), bt_status, (pct, charging, plugged), disk_pct, power_watts) =
                    cx.background_executor()
                        .spawn(async move {
                            let net = read_network();
                            let bt = read_bluetooth_status();
                            let bat = read_battery();
                            let disk = read_disk_usage();
                            let power = read_power_watts();
                            (net, bt, bat, disk, power)
                        })
                        .await;
                if first {
                    println!(
                        "[SPEED] first slow poll took {:.2?} (t+{:.2?})",
                        poll_start.elapsed(),
                        start.elapsed()
                    );
                    first = false;
                }
                let ok = this
                    .update(cx, |this, cx| {
                        this.state.network = net;
                        this.state.network_connected = connected;
                        this.state.network_signal = signal;
                        this.state.bt_status = bt_status;
                        this.state.battery_pct = pct;
                        this.state.battery_charging = charging;
                        this.state.battery_plugged = plugged;
                        this.state.disk_pct = disk_pct;
                        this.state.power_watts = power_watts;
                        cx.notify();
                    })
                    .is_ok();
                if !ok {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(5))
                    .await;
            }
        })
        .detach();

        // Battery history poll (60s, immediate first sample)
        cx.spawn(async move |_this, cx| loop {
            cx.background_executor()
                .spawn(async move {
                    let (pct, _, _) = read_battery();
                    crate::battery::append_sample(pct);
                })
                .await;
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
        })
        .detach();

        // Updates poll (60s)
        cx.spawn(async move |this, cx| loop {
            let count = cx
                .background_executor()
                .spawn(async move { read_updates_count() })
                .await;
            let ok = this
                .update(cx, |this, cx| {
                    this.state.updates = count;
                    cx.notify();
                })
                .is_ok();
            if !ok {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
        })
        .detach();

        this
    }

    fn notify_swipe_widget(&mut self, target: &str, cx: &mut Context<Self>) -> bool {
        match target {
            "network" => {
                if let Some(h) = &self.wifi_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.wifi_window = None;
                }
            }
            "bluetooth" => {
                if let Some(h) = &self.bt_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.bt_window = None;
                }
            }
            "hardware" => {
                if let Some(h) = &self.hw_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.hw_window = None;
                }
            }
            "clock" => {
                if let Some(h) = &self.time_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.time_window = None;
                }
            }
            "updates" => {
                if let Some(h) = &self.updates_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.updates_window = None;
                }
            }
            "battery" => {
                if let Some(h) = &self.battery_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.battery_window = None;
                }
            }
            "appmenu" => {
                if let Some(h) = &self.launcher_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.launcher_window = None;
                }
            }
            "language" => {
                if let Some(h) = &self.language_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.language_window = None;
                }
            }
            "exit" => {
                if let Some(h) = &self.power_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.power_window = None;
                }
            }
            "audio" => {
                if let Some(h) = &self.sound_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.sound_window = None;
                }
            }
            _ => {}
        }
        false
    }

    fn close_swipe_widget(&mut self, target: &str, cx: &mut Context<Self>) {
        match target {
            "network" => {
                if let Some(h) = self.wifi_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "bluetooth" => {
                if let Some(h) = self.bt_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "hardware" => {
                if let Some(h) = self.hw_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "clock" => {
                if let Some(h) = self.time_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "updates" => {
                if let Some(h) = self.updates_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "battery" => {
                if let Some(h) = self.battery_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "appmenu" => {
                if let Some(h) = self.launcher_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "language" => {
                if let Some(h) = self.language_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "exit" => {
                if let Some(h) = self.power_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            "audio" => {
                if let Some(h) = self.sound_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            _ => {}
        }
    }

    fn record_position(&mut self, name: &str, event: &MouseDownEvent) -> ElementPosition {
        let click_x = event.position.x.as_f32();
        let click_y = event.position.y.as_f32();
        let pos = ElementPosition {
            name: name.to_string(),
            click_x,
            click_y,
            bar_width: self.bar_width,
            bar_height: BAR_HEIGHT,
            right_distance: (self.bar_width - click_x).max(0.0),
        };
        self.positions.insert(name.to_string(), pos.clone());
        write_positions_file(&self.positions);
        pos
    }

    fn toggle_bluetooth_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.bt_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("bluetooth", event);
        let bluetooth_service = self.bluetooth_service.clone();
        let bt_enabled = self.config.enable_bluetooth_functionality;
        let (powered, devices) = bluetooth_service
            .lock()
            .map(|service| (service.is_powered(), service.get_devices()))
            .unwrap_or((false, Vec::new()));
        let content_width = crate::bluetooth_widget_width(&devices, window);
        let width = content_width + 72.0;
        let raw_right_margin = pos.right_distance - width / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let options = crate::build_bluetooth_window_options(
            &self.config,
            cx,
            Some(right_margin),
            flush_right,
            devices.len(),
            content_width,
        );

        let open_task = cx.open_window(options, move |window, cx| {
            let bluetooth_service = bluetooth_service.clone();
            cx.new(move |cx| {
                BluetoothWidget::new(
                    window,
                    cx,
                    bluetooth_service,
                    bt_enabled,
                    powered,
                    devices,
                    flush_right,
                )
            })
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.bt_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn hardware_snapshot(&self) -> HardwareSnapshot {
        HardwareSnapshot {
            cpu_pct: self.state.cpu_pct,
            mem_pct: self.state.mem_pct,
            disk_pct: self.state.disk_pct,
            power_watts: self.state.power_watts.clone(),
        }
    }

    fn toggle_launcher_widget(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.launcher_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let initial_apps = self.launcher_apps.clone();
        let initial_count = if initial_apps.is_empty() {
            crate::ui::launcher_window::LAUNCHER_MAX_VISIBLE_ROWS
        } else {
            initial_apps.len()
        };
        let (options, widget_height) = crate::build_launcher_window_options(cx, initial_count);

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| LauncherWidget::new(window, cx, initial_apps, widget_height))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.launcher_window = Some(handle);
                });
            }
        })
        .detach();

        let refresh_task = cx
            .background_executor()
            .spawn(async move { crate::launcher::load_applications() });
        cx.spawn(async move |this, cx| {
            let apps = refresh_task.await;
            let _ = this.update(cx, |this, cx| {
                this.launcher_apps = apps.clone();
                if let Some(handle) = &this.launcher_window {
                    let _ = handle.update(cx, |widget, _window, cx| {
                        widget.set_results(apps, cx);
                    });
                }
            });
        })
        .detach();
    }

    fn toggle_language_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.language_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let state = crate::language::read_keyboard_layouts();
        let (layouts, current_idx) = match state {
            Some(s) => (s.names, s.current_idx),
            None => (Vec::new(), 0),
        };
        let pos = self.record_position("language", event);
        let raw_left_margin = pos.click_x - (language_widget_width(layouts.len()) + 72.0) / 2.0;
        let flush_left = raw_left_margin <= 0.0;
        let left_margin = raw_left_margin.max(0.0).round();
        let blocked = crate::language::load_blocked_languages();
        let (options, widget_height) =
            crate::build_language_window_options(cx, left_margin, flush_left, layouts.len());

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| {
                LanguageWidget::new(
                    window,
                    cx,
                    layouts,
                    current_idx,
                    blocked,
                    widget_height,
                    flush_left,
                )
            })
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.language_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_battery_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.battery_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("battery", event);
        let raw_right_margin = pos.right_distance - (BATTERY_WIDGET_WIDTH + 72.0) / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let options = crate::build_battery_window_options(cx, Some(right_margin), flush_right);
        let samples = crate::battery::load_last_24h();
        let pct = self.state.battery_pct;
        let charging = self.state.battery_charging;
        let plugged = self.state.battery_plugged;

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| {
                BatteryWidget::new(window, cx, samples, pct, charging, plugged, flush_right)
            })
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.battery_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_hardware_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.hw_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("hardware", event);
        let raw_right_margin = pos.right_distance - (HARDWARE_WIDGET_WIDTH + 72.0) / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let options = crate::build_hardware_window_options(cx, Some(right_margin), flush_right);
        let snapshot = self.hardware_snapshot();
        let history = self.hardware_history.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| HardwareWidget::new(window, cx, snapshot, history, flush_right))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.hw_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_wifi_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.wifi_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("network", event);
        let wifi_service = self.wifi_service.clone();

        cx.spawn_in(window, async move |this, cx| {
            let (enabled, networks) = cx
                .background_executor()
                .spawn(async move {
                    let service = crate::wifi::WifiService::new();
                    (service.is_enabled(), service.get_networks())
                })
                .await;

            let open_task = this.update_in(cx, |this, window, cx| {
                if this.wifi_window.is_some() {
                    return None;
                }
                let content_width = crate::wifi_widget_width(&networks, window);
                let width = content_width + 72.0;
                let left_margin = (pos.click_x - width / 2.0).max(0.0).round();
                let options = crate::build_wifi_window_options(
                    &this.config,
                    cx,
                    left_margin,
                    networks.len(),
                    content_width,
                );
                let wifi_service = wifi_service.clone();
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| WifiWidget::new(window, cx, wifi_service, enabled, networks))
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| {
                        this.wifi_window = Some(handle);
                    });
                }
            }
        })
        .detach();
    }

    fn open_time_widget_pinned(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = &self.time_window {
            if handle
                .update(cx, |widget, _window, cx| {
                    widget.set_close_on_unfocus(false);
                    cx.notify();
                })
                .is_ok()
            {
                return;
            }
            self.time_window = None;
        }

        let (right_margin, flush_right) = if let Some(pos) = self.positions.get("clock") {
            let raw = pos.right_distance - (TIME_WIDGET_WIDTH + 72.0) / 2.0;
            (raw.max(0.0).round(), raw <= 0.0)
        } else {
            (24.0, false)
        };
        let options = crate::build_time_window_options(cx, Some(right_margin), flush_right);
        let timer = self.timer_state.clone();
        let world_tz = self.world_clock_tz.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TimeWidget::new(window, cx, timer, world_tz, flush_right, false))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.time_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_time_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.time_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("clock", event);
        let raw_right_margin = pos.right_distance - (TIME_WIDGET_WIDTH + 72.0) / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let options = crate::build_time_window_options(cx, Some(right_margin), flush_right);
        let timer = self.timer_state.clone();
        let world_tz = self.world_clock_tz.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TimeWidget::new(window, cx, timer, world_tz, flush_right, true))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.time_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_updates_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.updates_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("updates", event);
        let raw_right_margin = pos.right_distance - (UPDATES_WIDGET_WIDTH + 72.0) / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let initial_count = {
            let guard = self.updates_state.lock().unwrap();
            if guard.fetched {
                guard.updates.len()
            } else {
                self.state.updates as usize
            }
        };
        let options = crate::build_updates_window_options(
            cx,
            initial_count,
            Some(right_margin),
            flush_right,
        );
        let shared_state = self.updates_state.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| UpdatesWidget::new(window, cx, shared_state, flush_right))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.updates_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_power_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.power_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("exit", event);
        let raw_right_margin = pos.right_distance - (POWER_WIDGET_WIDTH + 72.0) / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let options = crate::build_power_window_options(cx, Some(right_margin), flush_right);

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| PowerWidget::new(window, cx, flush_right))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.power_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn toggle_sound_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(handle) = self.sound_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("audio", event);
        let raw_right_margin = pos.right_distance - (SOUND_WIDGET_WIDTH + 72.0) / 2.0;
        let flush_right = raw_right_margin <= 0.0;
        let right_margin = raw_right_margin.max(0.0).round();
        let sinks = crate::audio::AudioService::list_sinks().unwrap_or_default();
        let sources = crate::audio::AudioService::list_sources().unwrap_or_default();
        let options = crate::build_sound_window_options(
            cx,
            Some(right_margin),
            flush_right,
            sinks.len(),
            sources.len(),
        );

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| SoundWidget::new(window, cx, sinks, sources, flush_right))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.sound_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn open_tray_menu(&mut self, menu: TrayMenu, bar_width: f32, cx: &mut Context<Self>) {
        if let Some(handle) = self.tray_menu_window.take() {
            let mut same_menu = false;
            let _ = handle.update(cx, |popup, window, cx| {
                same_menu = popup.menu.key == menu.key;
                popup.start_close(window, cx);
            });
            if same_menu {
                return;
            }
        }

        let Some(tray_service) = self.tray_service.clone() else {
            return;
        };

        let fillet_size = 36.0_f32;
        let menu_width = 220.0_f32;
        let window_width = menu_width + fillet_size * 2.0;
        let row_height = 36.0_f32;
        let sep_height = 11.0_f32;
        let gap_height = if menu.items.len() > 1 {
            (menu.items.len() - 1) as f32 * 2.0
        } else {
            0.0
        };
        let content_height: f32 = menu
            .items
            .iter()
            .map(|item| if item.is_separator { sep_height } else { row_height })
            .sum();
        let menu_height = (content_height + gap_height + 24.0).clamp(48.0, 480.0);
        let right_margin = (bar_width - menu.x - window_width / 2.0)
            .max(0.0)
            .round();

        let window_size = Size {
            width: px(window_width),
            height: px(menu_height),
        };
        let options = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(0.), px(0.)),
                    size: window_size,
                })),
                app_id: Some("tybar-tray-menu".to_string()),
                window_background: WindowBackgroundAppearance::Transparent,
                kind: WindowKind::LayerShell(LayerShellOptions {
                    namespace: "tybar-tray-menu".to_string(),
                    layer: Layer::Overlay,
                    anchor: Anchor::TOP | Anchor::RIGHT,
                    exclusive_zone: Some(px(0.)),
                    margin: Some((px(0.), px(right_margin), px(0.), px(0.))),
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    ..Default::default()
                }),
                focus: true,
                show: true,
                is_resizable: false,
                is_movable: false,
                inactive_frame_interval: None,
                ..Default::default()
            }
        } else {
            WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(menu.x), px(BAR_HEIGHT + 2.0)),
                    size: window_size,
                })),
                app_id: Some("tybar-tray-menu".to_string()),
                window_background: WindowBackgroundAppearance::Transparent,
                focus: true,
                show: true,
                is_resizable: false,
                inactive_frame_interval: None,
                ..Default::default()
            }
        };

        let open_task = cx.open_window(options, move |_window, cx| {
            cx.new(|_| TrayMenuPopup {
                menu,
                tray_service,
                hovered_id: None,
                was_hovered: false,
                close_started: None,
                menu_height,
            })
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = open_task.await {
                let _ = this.update(cx, |this, _| {
                    this.tray_menu_window = Some(handle);
                });
            }
        })
        .detach();
    }

    fn module_pill(
        &self,
        id: &'static str,
        icon: Option<(&'static str, u32)>,
        label: impl Into<SharedString>,
        text_size: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let is_hovered = self.hovered.as_deref() == Some(id) && id != "appmenu";
        let bg = if is_hovered {
            rgba(0xffffff1a)
        } else {
            rgba(0x00000000)
        };
        let fg = rgb(0xffffff);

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
            .text_color(fg)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = Some(id.to_string());
                } else if this.hovered.as_deref() == Some(id) {
                    this.hovered = None;
                }
                cx.notify();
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

        if SWIPEABLE_WIDGETS.contains(&id) {
            let pill_bounds = self.pill_bounds.clone();
            el = el.relative().child(
                div().absolute().inset_0().child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            if let Ok(mut map) = pill_bounds.lock() {
                                map.insert(id, bounds);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .size_full(),
                ),
            );
        }

        el
    }
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !window.is_window_hovered() && self.hovered.is_some() {
            self.hovered = None;
        }

        let s = &self.state;

        // Left: Arch logo button
        let arch = self
            .module_pill("arch", Some(("icons/arch.svg", 0xf38ba8)), "", 15.0, cx)
            .mr(px(0.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.record_position("arch", event);
                    this.toggle_launcher_widget(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, _| {
                    this.record_position("arch", event);
                    spawn_detached("niri", &["msg", "action", "show-hotkey-overlay"]);
                }),
            );

        // Center: app menu (no icon)
        let appmenu = self
            .module_pill("appmenu", None, "", 15.0, cx)
            .min_w(px(120.))
            .h(px(BAR_HEIGHT))
            .mr(px(0.))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, _, cx| {
                    if !this.swipe_suppressed_click && this.swipe_target.is_none() {
                        this.toggle_launcher_widget(cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, _| {
                    this.record_position("appmenu", event);
                    spawn_detached("niri", &["msg", "action", "show-hotkey-overlay"]);
                }),
            );

        // Left: workspaces (keep 1-5 visible, plus any occupied/active/urgent)
        let mut ws_row = div()
            .id("workspaces")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .px(px(4.))
            .on_scroll(cx.listener(|_, event: &ScrollEvent, _, _| {
                let delta_y = event.delta.pixel_delta(px(16.)).y.as_f32();
                if delta_y > 0.0 {
                    spawn_detached("niri", &["msg", "action", "focus-workspace-up"]);
                } else if delta_y < 0.0 {
                    spawn_detached("niri", &["msg", "action", "focus-workspace-down"]);
                }
            }));

        for ws in &s.workspaces {
            let show = ws.idx <= 5 || ws.is_focused || ws.is_urgent || ws.has_windows;
            if !show {
                continue;
            }
            let idx = ws.idx;
            let ws_key = format!("ws-{idx}");
            let is_hovered = self.hovered.as_deref() == Some(ws_key.as_str());
            let bg_color = if ws.is_focused {
                rgba(0xffffff2e)
            } else if is_hovered {
                rgba(0xffffff1a)
            } else {
                rgba(0x00000000)
            };
            let fg_color = rgb(0xffffff);
            let ws_key_hover = ws_key.clone();
            ws_row = ws_row.child(
                div()
                    .id(("ws", idx as usize))
                    .px(px(7.))
                    .py(px(1.))
                    .rounded(px(15.))
                    .cursor_pointer()
                    .bg(bg_color)
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg_color)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(ws_key_hover.clone());
                        } else if this.hovered.as_deref() == Some(ws_key_hover.as_str()) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, _| {
                            let mut cmd = niri_cmd();
                            let _ = cmd
                                .args(["msg", "action", "focus-workspace", &idx.to_string()])
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .spawn();
                        }),
                    )
                    .child(idx.to_string()),
            );
        }

        // Left: language
        let lang = self
            .module_pill("language", None, s.language.clone(), 14.0, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.toggle_language_widget(event, cx);
                }),
            );

        // Left: network
        let network = if s.network_connected {
            let icon_size = 19.0_f32;
            let sig = s.network_signal.unwrap_or(100).min(100) as f32;
            let bars: [(&'static str, f32, f32); 4] = [
                ("icons/wifi-bar-1.svg", 0.0, 25.0),
                ("icons/wifi-bar-2.svg", 25.0, 50.0),
                ("icons/wifi-bar-3.svg", 50.0, 75.0),
                ("icons/wifi-bar-4.svg", 75.0, 100.0),
            ];
            let mut wifi_icon_el = div()
                .relative()
                .size(px(icon_size))
                .flex_none();
            for (path, lo, hi) in bars {
                let fill = ((sig - lo) / (hi - lo)).clamp(0.0, 1.0);
                wifi_icon_el = wifi_icon_el
                    .child(
                        svg()
                            .path(path)
                            .size(px(icon_size))
                            .absolute()
                            .top_0()
                            .left_0()
                            .text_color(rgba(0xcdd6f438)),
                    )
                    .when(fill > 0.0, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .h(px(icon_size))
                                .w(px(icon_size * fill))
                                .overflow_hidden()
                                .child(
                                    svg()
                                        .path(path)
                                        .size(px(icon_size))
                                        .flex_none()
                                        .text_color(rgb(0xcdd6f4)),
                                ),
                        )
                    });
            }
            self.module_pill("network", None, "", 14.0, cx)
                .gap(px(8.))
                .child(wifi_icon_el)
                .child(s.network.clone())
        } else {
            self.module_pill("network", Some(("icons/wifi.svg", 0xf38ba8)), "Disconnected", 14.0, cx)
        }
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event, window, cx| {
                this.toggle_wifi_widget(event, window, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event, _, _| {
                this.record_position("network", event);
                spawn_detached("nm-applet", &[]);
            }),
        );

        // Right: system tray
        let mut tray_row = div()
            .id("tray")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .px(px(4.));

        for (idx, item) in s.tray_items.iter().enumerate() {
            let key_left = item.key.clone();
            let key_mid = item.key.clone();
            let key_right = item.key.clone();
            let hover_key = format!("tray-{}", item.key);
            let hover_key_cb = hover_key.clone();
            let is_hovered = self.hovered.as_deref() == Some(hover_key.as_str());

            let icon_el: gpui::AnyElement = if let Some(path) = &item.icon_path {
                img(path.clone()).w(px(16.)).h(px(16.)).into_any_element()
            } else if let Some(pixmap) = &item.icon_pixmap {
                img(pixmap.clone()).w(px(16.)).h(px(16.)).into_any_element()
            } else {
                let initial = item
                    .title
                    .chars()
                    .next()
                    .or_else(|| item.icon_name.chars().next())
                    .unwrap_or('•')
                    .to_string();
                div()
                    .text_size(px(12.))
                    .text_color(rgb(0xcdd6f4))
                    .child(initial)
                    .into_any_element()
            };

            tray_row = tray_row.child(
                div()
                    .id(("tray-item", idx))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.))
                    .h(px(22.))
                    .rounded(px(11.))
                    .cursor_pointer()
                    .bg(if is_hovered {
                        rgba(0xffffff1a)
                    } else {
                        rgba(0x00000000)
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(hover_key_cb.clone());
                        } else if this.hovered.as_deref() == Some(hover_key_cb.as_str()) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            if let Some(tray) = &this.tray_service {
                                tray.activate(
                                    &key_left,
                                    event.position.x.as_f32() as i32,
                                    event.position.y.as_f32() as i32,
                                );
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            if let Some(tray) = &this.tray_service {
                                tray.secondary_activate(
                                    &key_mid,
                                    event.position.x.as_f32() as i32,
                                    event.position.y.as_f32() as i32,
                                );
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if let Some(handle) = this.tray_menu_window.take() {
                                if handle
                                    .update(cx, |popup, window, cx| {
                                        popup.start_close(window, cx);
                                    })
                                    .is_ok()
                                {
                                    return;
                                }
                            }
                            if let Some(tray) = &this.tray_service {
                                let x = event.position.x.as_f32() as i32;
                                let y = event.position.y.as_f32() as i32;
                                tray.context_menu(&key_right, x, y);
                                let tray_clone = tray.clone();
                                let bar_width = this.bar_width;
                                cx.spawn(async move |this, cx| {
                                    for _ in 0..40 {
                                        cx.background_executor()
                                            .timer(Duration::from_millis(25))
                                            .await;
                                        if let Some(menu) = tray_clone.take_pending_menu() {
                                            let _ = this.update(cx, |this, cx| {
                                                this.open_tray_menu(menu, bar_width, cx);
                                            });
                                            break;
                                        }
                                    }
                                })
                                .detach();
                            }
                        }),
                    )
                    .child(icon_el),
            );
        }

        // Right: updates (blue icon, white text — blinks when pacman awaits Yes/No)
        let updates_alerting = self.updates_window.is_none()
            && self.updates_state.lock().unwrap().needs_attention();
        let updates_base = self
            .module_pill(
                "updates",
                Some(("icons/download.svg", 0x89b4fa)),
                s.updates.to_string(),
                14.0,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.toggle_updates_widget(event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, _| {
                    this.record_position("updates", event);
                    spawn_detached("pamac-manager", &[]);
                }),
            );
        let updates = if updates_alerting {
            updates_base
                .text_color(rgb(0xf38ba8))
                .with_animation(
                    "updates-confirm-alert",
                    Animation::new(Duration::from_millis(800)).repeat(),
                    |el, delta| {
                        let wave = (delta * std::f32::consts::TAU).sin().abs();
                        let alpha = (0.18 + wave * 0.42).clamp(0.0, 1.0);
                        let bg = gpui::Rgba {
                            r: 0xf3 as f32 / 255.0,
                            g: 0x8b as f32 / 255.0,
                            b: 0xa8 as f32 / 255.0,
                            a: alpha,
                        };
                        el.bg(bg)
                    },
                )
                .into_any_element()
        } else {
            updates_base.into_any_element()
        };

        // Right: pulseaudio (blue/red icon, white text)
        let (vol_icon, vol_color) = if s.volume_muted {
            ("icons/audio-volume-muted.svg", 0xf38ba8)
        } else {
            ("icons/audio-volume-high.svg", 0x89b4fa)
        };
        let audio = self
            .module_pill(
                "audio",
                Some((vol_icon, vol_color)),
                format!("{}%", s.volume_pct),
                14.0,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.toggle_sound_widget(event, cx);
                }),
            );

        // Right: bluetooth (blue icon, white text; spawns bluetooth-widget centered under the clicked icon)
        let bluetooth = self
            .module_pill(
                "bluetooth",
                Some(("icons/bluetooth.svg", 0x89b4fa)),
                s.bt_status.clone(),
                14.0,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.toggle_bluetooth_widget(event, window, cx);
                }),
            );

        // Right: battery (colored icon, white text)
        let (bat_icon, bat_color) = if s.battery_charging || s.battery_plugged {
            ("icons/battery-charging.svg", 0xa6e3a1)
        } else if s.battery_pct <= 20 {
            ("icons/battery.svg", 0xf38ba8)
        } else if s.battery_pct <= 40 {
            ("icons/battery.svg", 0xfab387)
        } else if s.battery_pct <= 60 {
            ("icons/battery.svg", 0xf9e2af)
        } else {
            ("icons/battery.svg", 0xa6e3a1)
        };
        let battery = self
            .module_pill(
                "battery",
                Some((bat_icon, bat_color)),
                format!("{}%", s.battery_pct),
                14.0,
                cx,
            )
            .gap(px(10.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _window, cx| {
                    this.toggle_battery_widget(event, cx);
                }),
            );

        // Right: group/hardware (left-click widget, right-click inline drawer to the left of the icon)
        let hw_hovered = self.hovered.as_deref() == Some("hardware");
        let hw_chip = |label: &'static str, value: String, color: gpui::Rgba| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(1.))
                .rounded_full()
                .bg(rgba(0xffffff14))
                .text_size(px(12.))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(label),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xffffff))
                        .child(value),
                )
        };

        let mut hardware = div()
            .id("hardware")
            .flex()
            .flex_row()
            .items_center()
            .rounded_full()
            .when(self.hardware_expanded, |el| {
                el.bg(rgba(0xffffff14))
                    .border_1()
                    .border_color(rgba(0xcba6f755))
                    .pl(px(4.))
            });

        if self.hardware_expanded {
            let closing = self.hardware_closing;
            let anim = if closing {
                Animation::new(Duration::from_millis(260)).with_easing(close_ease)
            } else {
                Animation::new(Duration::from_millis(260)).with_easing(macos_swipe_ease)
            };
            let drawer = div()
                .id("hardware-drawer")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .overflow_hidden()
                .child(hw_chip("C", format!("{}%", s.cpu_pct), rgb(0x89b4fa)))
                .child(hw_chip("M", format!("{}%", s.mem_pct), rgb(0xcba6f7)))
                .child(hw_chip("D", format!("{}%", s.disk_pct), rgb(0x94e2d5)))
                .child(hw_chip("P", s.power_watts.clone(), rgb(0xf9e2af)))
                .with_animation(
                    ("hardware-drawer-anim", if closing { 1usize } else { 0usize }),
                    anim,
                    move |el, delta| {
                        let ratio = if closing { 1.0 - delta } else { delta };
                        el.w(px(ratio * 215.0)).opacity(ratio)
                    },
                );
            hardware = hardware.child(drawer);
        }

        hardware = hardware.child(
            div()
                .id("hardware-button")
                .relative()
                .flex()
                .flex_row()
                .items_center()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(15.))
                .cursor_pointer()
                .bg(if hw_hovered {
                    rgba(0xffffff1a)
                } else {
                    rgba(0x00000000)
                })
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.hovered = Some("hardware".to_string());
                    } else if this.hovered.as_deref() == Some("hardware") {
                        this.hovered = None;
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event, _, cx| {
                        this.toggle_hardware_widget(event, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event, _, cx| {
                        this.record_position("hardware", event);
                        this.hardware_anim_gen = this.hardware_anim_gen.wrapping_add(1);
                        let gen = this.hardware_anim_gen;
                        if this.hardware_expanded && !this.hardware_closing {
                            this.hardware_closing = true;
                            cx.notify();
                            cx.spawn(async move |this, cx| {
                                cx.background_executor()
                                    .timer(Duration::from_millis(260))
                                    .await;
                                let _ = this.update(cx, |this, cx| {
                                    if this.hardware_anim_gen == gen && this.hardware_closing {
                                        this.hardware_expanded = false;
                                        this.hardware_closing = false;
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        } else {
                            this.hardware_expanded = true;
                            this.hardware_closing = false;
                            cx.notify();
                        }
                    }),
                )
                .child(
                    svg()
                        .path("icons/cpu.svg")
                        .size(px(15.))
                        .flex_none()
                        .text_color(rgb(0xcba6f7)),
                )
                .child({
                    let pill_bounds = self.pill_bounds.clone();
                    div().absolute().inset_0().child(
                        gpui::canvas(
                            move |bounds, _, _| {
                                if let Ok(mut map) = pill_bounds.lock() {
                                    map.insert("hardware", bounds);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .size_full(),
                    )
                }),
        );

        // Right: clock
        let clock_alerting = self.timer_alerting;
        let clock_base = self
            .module_pill("clock", None, s.clock.clone(), 15.0, cx)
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
                cx.listener(|this, event, _, _| {
                    this.timer_alerting = false;
                    stop_timer_sound(&this.timer_sound_child);
                    this.record_position("clock", event);
                    spawn_detached("tytimers", &[]);
                }),
            );
        let clock = if clock_alerting {
            clock_base
                .text_color(rgb(0xf38ba8))
                .with_animation(
                    "clock-timer-alert",
                    Animation::new(Duration::from_millis(800)).repeat(),
                    |el, delta| {
                        let wave = (delta * std::f32::consts::TAU).sin().abs();
                        let alpha = (0.18 + wave * 0.42).clamp(0.0, 1.0);
                        let bg = gpui::Rgba {
                            r: 0xf3 as f32 / 255.0,
                            g: 0x8b as f32 / 255.0,
                            b: 0xa8 as f32 / 255.0,
                            a: alpha,
                        };
                        el.bg(bg)
                    },
                )
                .into_any_element()
        } else {
            clock_base.into_any_element()
        };

        // Right: exit
        let exit = self
            .module_pill("exit", None, "", 16.0, cx)
            .justify_center()
            .px(px(0.))
            .py(px(0.))
            .size(px(24.))
            .mr(px(8.))
            .child(
                gpui::svg()
                    .path("icons/power.svg")
                    .size(px(15.))
                    .text_color(rgb(0xf38ba8)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.toggle_power_widget(event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, _| {
                    this.record_position("exit", event);
                    spawn_shell("wlogout -l ~/.config/niri/wlogout-layout");
                }),
            );

        // Root bar container
        let mut elements: HashMap<&'static str, gpui::AnyElement> = HashMap::new();
        elements.insert("arch", arch.into_any_element());
        elements.insert("appmenu", appmenu.into_any_element());
        elements.insert("workspaces", ws_row.into_any_element());
        elements.insert("language", lang.into_any_element());
        elements.insert("network", network.into_any_element());
        elements.insert("tray", tray_row.into_any_element());
        elements.insert("updates", updates.into_any_element());
        elements.insert("audio", audio.into_any_element());
        elements.insert("bluetooth", bluetooth.into_any_element());
        elements.insert("battery", battery.into_any_element());
        elements.insert("hardware", hardware.into_any_element());
        elements.insert("clock", clock.into_any_element());
        elements.insert("exit", exit.into_any_element());

        let mut left_row = div().flex().flex_row().items_center().gap(px(2.));
        for name in &self.config.layout.left {
            if let Some(el) = elements.remove(name.as_str()) {
                left_row = left_row.child(el);
            }
        }

        let mut center_row = div().flex().flex_row().items_center().gap(px(2.));
        for name in &self.config.layout.center {
            if let Some(el) = elements.remove(name.as_str()) {
                center_row = center_row.child(el);
            }
        }

        let mut right_row = div().flex().flex_row().items_center().gap(px(2.));
        for name in &self.config.layout.right {
            if let Some(el) = elements.remove(name.as_str()) {
                right_row = right_row.child(el);
            }
        }

        let entity = cx.entity().clone();
        window.on_mouse_event(move |event: &MouseDownEvent, _, _, cx| {
            if event.button == MouseButton::Left {
                let _ = entity.update(cx, |this, _| {
                    let x = event.position.x.as_f32();
                    let y = event.position.y.as_f32();
                    this.swipe_start = Some((x, y, Instant::now()));
                    this.swipe_target = None;
                    this.swipe_suppressed_click = false;
                });
            }
        });

        let entity = cx.entity().clone();
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, _, event_window, cx| {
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
                let Some((start_x, start_y, _start_time)) = this.swipe_start else {
                    return;
                };
                if let Some(target) = this.swipe_target {
                    crate::ui::set_swipe_drag_y(Some(y.max(0.0)));
                    this.notify_swipe_widget(target, cx);
                    return;
                }
                let dy = y - start_y;
                if dy < SWIPE_THRESHOLD_PX {
                    return;
                }

                let closest = {
                    let bounds_map = this.pill_bounds.lock().ok();
                    SWIPEABLE_WIDGETS
                        .iter()
                        .filter_map(|name| {
                            let center_x = bounds_map
                                .as_ref()
                                .and_then(|m| m.get(name))
                                .map(|b| b.origin.x.as_f32() + b.size.width.as_f32() / 2.0)
                                .or_else(|| this.positions.get(*name).map(|p| p.click_x))?;
                            Some((*name, center_x, (center_x - start_x).abs()))
                        })
                        .min_by(|a, b| a.2.total_cmp(&b.2))
                };

                let Some((target, target_x, _)) = closest else {
                    this.swipe_start = None;
                    return;
                };
                this.swipe_target = Some(target);
                crate::ui::set_swipe_drag_y(Some(y.max(0.0)));

                let synth_event = MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(target_x), px(start_y)),
                    modifiers: event.modifiers,
                    click_count: 1,
                    first_mouse: false,
                };
                match target {
                    "appmenu" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_launcher_widget(cx);
                        }
                    }
                    "language" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_language_widget(&synth_event, cx);
                        }
                    }
                    "network" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_wifi_widget(&synth_event, event_window, cx);
                        }
                    }
                    "bluetooth" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_bluetooth_widget(&synth_event, event_window, cx);
                        }
                    }
                    "hardware" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_hardware_widget(&synth_event, cx);
                        }
                    }
                    "clock" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_time_widget(&synth_event, cx);
                        }
                    }
                    "updates" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_updates_widget(&synth_event, cx);
                        }
                    }
                    "battery" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_battery_widget(&synth_event, cx);
                        }
                    }
                    "exit" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_power_widget(&synth_event, cx);
                        }
                    }
                    "audio" => {
                        if !this.notify_swipe_widget(target, cx) {
                            this.toggle_sound_widget(&synth_event, cx);
                        }
                    }
                    _ => {}
                }
            });
        });

        let entity = cx.entity().clone();
        window.on_mouse_event(move |event: &gpui::MouseUpEvent, _, _, cx| {
            if event.button == MouseButton::Left {
                let _ = entity.update(cx, |this, cx| {
                    this.swipe_start = None;
                    if let Some(target) = this.swipe_target.take() {
                        this.swipe_suppressed_click = true;
                        let last_y = crate::ui::get_swipe_drag_y().unwrap_or(0.0);
                        if last_y < 100.0 {
                            this.close_swipe_widget(target, cx);
                        } else {
                            crate::ui::set_swipe_drag_y(None);
                            this.notify_swipe_widget(target, cx);
                        }
                    }
                });
            }
        });

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(BAR_HEIGHT))
            .pl(px(10.))
            .pr(px(4.))
            .bg(rgba(0x000000ff))
            .font_family("Fira Sans")
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(0xffffff))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    let x = event.position.x.as_f32();
                    let y = event.position.y.as_f32();
                    this.swipe_start = Some((x, y, Instant::now()));
                    this.swipe_target = None;
                    this.swipe_suppressed_click = false;
                }),
            )
            .child(left_row)
            .child(center_row)
            .child(right_row)
    }
}

struct TrayMenuPopup {
    menu: TrayMenu,
    tray_service: Arc<TrayService>,
    hovered_id: Option<i32>,
    was_hovered: bool,
    close_started: Option<Instant>,
    menu_height: f32,
}

impl TrayMenuPopup {
    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_started.is_some() {
            return;
        }
        self.close_started = Some(Instant::now());
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(WIDGET_CLOSE_DURATION)
                .await;
            let _ = this.update_in(cx, |_this, window, _cx| {
                window.remove_window();
            });
        })
        .detach();
    }
}

impl Render for TrayMenuPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("tray-menu-body")
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .p(px(8.))
            .gap(px(2.))
            .rounded_b(px(12.))
            .bg(rgba(0x000000ff))
            .text_sm()
            .text_color(rgb(0xffffff));

        for item in &self.menu.items {
            if item.is_separator {
                body = body.child(
                    div()
                        .w_full()
                        .h(px(1.))
                        .my(px(4.))
                        .bg(rgba(0xffffff33)),
                );
                continue;
            }

            let id = item.id;
            let enabled = item.enabled;
            let is_hovered = enabled && self.hovered_id == Some(id);
            let menu_key = self.menu.key.clone();
            let prefix = match item.checked {
                Some(true) => "✓ ",
                Some(false) => "   ",
                None => "",
            };
            let label = format!("{prefix}{}", item.label);

            let mut row = div()
                .id(("tray-menu-item", id as usize))
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .px(px(12.))
                .py(px(6.))
                .rounded_sm()
                .bg(if is_hovered {
                    rgba(0xffffff1a)
                } else {
                    rgba(0x00000000)
                })
                .text_color(if enabled {
                    rgb(0xffffff)
                } else {
                    rgba(0xffffff66)
                })
                .child(label);

            if enabled {
                row = row
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered_id = Some(id);
                        } else if this.hovered_id == Some(id) {
                            this.hovered_id = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.tray_service.menu_click(&menu_key, id);
                            this.start_close(window, cx);
                        }),
                    );
            }

            body = body.child(row);
        }

        let animated = wrap_widget_animation_with_corners(
            "tray-menu",
            self.close_started.is_some(),
            self.menu_height,
            false,
            body,
        );

        div()
            .id("tray-menu-popup")
            .size_full()
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                if *hovered {
                    this.was_hovered = true;
                } else if this.was_hovered {
                    this.start_close(window, cx);
                }
            }))
            .child(animated)
    }
}

fn positions_file_path() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(base).join("topbar-positions.json")
}

fn write_positions_file(positions: &HashMap<String, ElementPosition>) {
    if let Ok(json) = serde_json::to_string_pretty(positions) {
        let _ = fs::write(positions_file_path(), json);
    }
}

fn spawn_detached(cmd: &str, args: &[&str]) {
    let _ = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn spawn_shell(script: &str) {
    spawn_detached("sh", &["-c", script]);
}

fn read_clock() -> String {
    Command::new("date")
        .arg("+%H:%M %a %d")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "--:--".to_string())
}

fn niri_cmd() -> Command {
    let mut cmd = Command::new("niri");
    if std::env::var_os("NIRI_SOCKET").is_none() {
        let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        if let Ok(entries) = fs::read_dir(&runtime_dir) {
            if let Some(sock) = entries
                .flatten()
                .map(|e| e.path())
                .find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("niri.") && n.ends_with(".sock"))
                        .unwrap_or(false)
                })
            {
                cmd.env("NIRI_SOCKET", sock);
            }
        }
    }
    cmd
}

fn parse_niri_workspaces(arr: &[serde_json::Value]) -> Vec<WorkspaceInfo> {
    let mut workspaces: Vec<WorkspaceInfo> = arr
        .iter()
        .filter_map(|w| {
            Some(WorkspaceInfo {
                idx: w.get("idx")?.as_u64()?,
                is_focused: w.get("is_focused").and_then(|v| v.as_bool()).unwrap_or(false),
                is_urgent: w.get("is_urgent").and_then(|v| v.as_bool()).unwrap_or(false),
                has_windows: w.get("active_window_id").map(|v| !v.is_null()).unwrap_or(false),
            })
        })
        .collect();
    workspaces.sort_by_key(|w| w.idx);
    workspaces
}

fn read_niri_workspaces() -> Vec<WorkspaceInfo> {
    let output = niri_cmd()
        .args(["msg", "-j", "workspaces"])
        .output()
        .ok();
    let Some(output) = output else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    parse_niri_workspaces(arr)
}

fn layout_name_to_flag(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.contains("ukrain") {
        "🇺🇦".to_string()
    } else if lower.contains("german") {
        "🇩🇪".to_string()
    } else if lower.contains("english") || lower.contains("us") || lower.contains("uk") {
        "🇬🇧".to_string()
    } else {
        name.chars().take(2).collect::<String>().to_uppercase()
    }
}

fn read_niri_language() -> String {
    let output = niri_cmd()
        .args(["msg", "-j", "keyboard-layouts"])
        .output()
        .ok();
    let Some(output) = output else {
        return "??".to_string();
    };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return "??".to_string();
    };
    let idx = val.get("current_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let name = val
        .get("names")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.get(idx))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    layout_name_to_flag(name)
}

fn read_network() -> (String, bool, Option<u32>) {
    let output = Command::new("nmcli")
        .args(["-t", "-f", "TYPE,STATE,CONNECTION", "dev"])
        .output()
        .ok();
    let Some(output) = output else {
        return ("No nmcli".to_string(), false, None);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 3 && parts[1] == "connected" {
            if parts[0] == "wifi" {
                let signal = Command::new("nmcli")
                    .args(["-t", "-f", "IN-USE,SIGNAL", "dev", "wifi"])
                    .output()
                    .ok()
                    .and_then(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .find_map(|l| l.strip_prefix("*:"))
                            .and_then(|s| s.trim().parse::<u32>().ok())
                    });
                return (parts[2].to_string(), true, signal);
            } else if parts[0] == "ethernet" {
                return (parts[2].to_string(), true, None);
            }
        }
    }
    ("Disconnected".to_string(), false, None)
}

fn read_volume() -> (u32, bool) {
    let output = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok();
    let Some(output) = output else {
        return (0, false);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let muted = text.contains("MUTED");
    let pct = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| (v * 100.0).round() as u32)
        .unwrap_or(0);
    (pct, muted)
}

fn read_bluetooth_status() -> String {
    let output = Command::new("bluetoothctl").arg("show").output().ok();
    let Some(output) = output else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains("Powered: yes") {
        "on".to_string()
    } else {
        "off".to_string()
    }
}

fn read_battery() -> (u32, bool, bool) {
    for bat in ["BAT1", "BAT0"] {
        let base = format!("/sys/class/power_supply/{bat}");
        if let Ok(cap) = fs::read_to_string(format!("{base}/capacity")) {
            let pct = cap.trim().parse::<u32>().unwrap_or(0);
            let status = fs::read_to_string(format!("{base}/status"))
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            let charging = status == "charging";
            let plugged = status == "full" || status == "not charging";
            return (pct, charging, plugged);
        }
    }
    (0, false, false)
}

fn read_power_watts() -> String {
    for bat in ["BAT1", "BAT0"] {
        let path = format!("/sys/class/power_supply/{bat}/power_now");
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(uw) = raw.trim().parse::<f64>() {
                return format!("{:.1} W", uw / 1_000_000.0);
            }
        }
    }
    "N/A".to_string()
}

fn read_cpu_times() -> Option<(u64, u64)> {
    let stat = fs::read_to_string("/proc/stat").ok()?;
    let line = stat.lines().next()?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|n| n.parse().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3];
    let total: u64 = nums.iter().sum();
    Some((idle, total))
}

fn read_cpu_usage(prev: &mut Option<(u64, u64)>) -> u32 {
    let Some(curr) = read_cpu_times() else {
        return 0;
    };
    let pct = if let Some(p) = *prev {
        let total_diff = curr.1.saturating_sub(p.1);
        let idle_diff = curr.0.saturating_sub(p.0);
        if total_diff > 0 {
            (((total_diff - idle_diff) as f64 / total_diff as f64) * 100.0).round() as u32
        } else {
            0
        }
    } else {
        0
    };
    *prev = Some(curr);
    pct
}

fn read_mem_usage() -> u32 {
    let Ok(meminfo) = fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    let mut total = 0u64;
    let mut avail = 0u64;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    if total == 0 {
        0
    } else {
        (((total - avail) as f64 / total as f64) * 100.0).round() as u32
    }
}

fn read_disk_usage() -> u32 {
    Command::new("df")
        .args(["--output=pcent", "/"])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .nth(1)
                .and_then(|l| l.trim().trim_end_matches('%').parse::<u32>().ok())
        })
        .unwrap_or(0)
}

fn read_updates_count() -> u32 {
    Command::new("sh")
        .args(["-c", "checkupdates 2>/dev/null | wc -l"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok())
        .unwrap_or(0)
}

pub fn build_bar_options(cx: &App) -> (WindowOptions, f32) {
    let bar_width = cx
        .primary_display()
        .or_else(|| cx.displays().into_iter().next())
        .map(|d| d.bounds().size.width.as_f32())
        .unwrap_or(1920.0);

    let size = Size {
        width: px(bar_width),
        height: px(BAR_HEIGHT),
    };

    let options = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size,
            })),
            app_id: Some("com.bluewidget.topbar".to_string()),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "gpui-topbar".to_string(),
                layer: Layer::Top,
                anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
                exclusive_zone: Some(px(BAR_HEIGHT)),
                margin: Some((px(0.), px(0.), px(0.), px(0.))),
                keyboard_interactivity: KeyboardInteractivity::None,
                ..Default::default()
            }),
            focus: false,
            show: true,
            is_resizable: false,
            is_movable: false,
            inactive_frame_interval: None,
            ..Default::default()
        }
    } else {
        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size,
            })),
            app_id: Some("com.bluewidget.topbar".to_string()),
            window_background: WindowBackgroundAppearance::Transparent,
            focus: false,
            show: true,
            is_resizable: false,
            inactive_frame_interval: None,
            ..Default::default()
        }
    };

    (options, bar_width)
}


