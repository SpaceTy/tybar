use crate::ui::recording_window::{
    recording_widget_height, RecordingWidget, RECORDING_WIDGET_WIDTH,
};
use crate::ui::clipboard_window::{
    clipboard_widget_height, ClipboardStart, ClipboardWidget, CLIPBOARD_DIVIDER_HEIGHT,
    CLIPBOARD_PREVIEW_WIDTH, CLIPBOARD_WIDTH,
};
use crate::ui::quickfiles::{Quickfiles, Listing};
use std::collections::{HashMap, HashSet};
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
use crate::ui::launcher_window::{LauncherStart, LauncherWidget};
use crate::ui::power_window::{PowerWidget, POWER_WIDGET_WIDTH};
use crate::ui::sound_window::{SoundWidget, SOUND_WIDGET_WIDTH};
use crate::ui::hardware_window::{
    HardwareHistory, HardwareSnapshot, HardwareWidget, HARDWARE_WIDGET_WIDTH,
};
use crate::ui::time_window::{
    spawn_timer_sound_loop, stop_timer_sound, TimeWidget, TimerState, TIME_WIDGET_WIDTH,
};
use crate::ui::popup::{
    build_popup_window_options, left_aligned_placement, right_aligned_placement, PopupCorners,
    PopupHorizontal, PopupLifecycle, PopupWindowSpec,
};
use crate::ui::updates_window::{UpdatesState, UpdatesWidget, UPDATES_WIDGET_WIDTH};
use crate::ui::wifi_window::WifiWidget;
use crate::ui::window::BluetoothWidget;
use crate::ui::{close_ease, macos_swipe_ease};
use crate::wifi::WifiService;

const BAR_HEIGHT: f32 = 28.0;

/// Single exhaustive source of truth for popup widgets that participate in
/// topbar swipe-down opening and pill-bounds tracking. Adding a variant here
/// causes the compiler to require wiring it into notify, close, and swipe open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PopupKind {
    AppMenu,
    Language,
    Network,
    Bluetooth,
    Hardware,
    Clock,
    Quickfiles,
    Clipboard,
    Recording,
    Updates,
    Audio,
    Battery,
    Theme,
    Exit,
}

impl PopupKind {
    const ALL: [Self; 14] = [
        Self::AppMenu,
        Self::Language,
        Self::Network,
        Self::Bluetooth,
        Self::Hardware,
        Self::Clock,
        Self::Quickfiles,
        Self::Clipboard,
        Self::Recording,
        Self::Updates,
        Self::Audio,
        Self::Battery,
        Self::Theme,
        Self::Exit,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::AppMenu => "appmenu",
            Self::Language => "language",
            Self::Network => "network",
            Self::Bluetooth => "bluetooth",
            Self::Hardware => "hardware",
            Self::Clock => "clock",
            Self::Quickfiles => "quickfiles",
            Self::Clipboard => "clipboard",
            Self::Recording => "recording",
            Self::Updates => "updates",
            Self::Audio => "audio",
            Self::Battery => "battery",
            Self::Theme => "theme",
            Self::Exit => "exit",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }
}

fn track_pill_bounds(
    kind: PopupKind,
    pill_bounds: Arc<Mutex<HashMap<PopupKind, Bounds<gpui::Pixels>>>>,
) -> impl IntoElement {
    div().absolute().inset_0().child(
        gpui::canvas(
            move |bounds, _, _| {
                if let Ok(mut map) = pill_bounds.lock() {
                    map.insert(kind, bounds);
                }
            },
            |_, _, _, _| {},
        )
        .size_full(),
    )
}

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
    id: u64,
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

fn bluetooth_status_label(powered: bool, devices: &[crate::bluetooth::BluetoothDevice]) -> String {
    if !powered {
        return "off".to_string();
    }
    devices
        .iter()
        .find(|device| device.connected && !device.name.is_empty())
        .map(|device| device.name.clone())
        .unwrap_or_else(|| "on".to_string())
}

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
    theme_window: Option<WindowHandle<crate::ui::theme_window::ThemeWindow>>,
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
            prev_cpu: read_cpu_times(),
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

        // Populate and prewarm the clipboard window before the first hotkey press.
        cx.spawn(async move |this, cx| {
            let items = cx
                .background_executor()
                .spawn(async move {
                    crate::clipboard::query_clipboard("", crate::clipboard::DEFAULT_CLIPBOARD_LIMIT)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.clipboard_items.is_empty() {
                    this.clipboard_items = items;
                }
                if this.clipboard_window.is_none() && this.clipboard_pending_toggle.is_none() {
                    this.create_clipboard(true, 24.0, cx);
                }
            });
        })
        .detach();

        // Populate the first launcher frame before the first hotkey press.
        let initial_apps = cx.background_executor().spawn(async {
            crate::launcher::load_applications().into_iter().map(Arc::new).collect()
        });
        cx.spawn(async move |this, cx| {
            let apps = initial_apps.await;
            let _ = this.update(cx, |this, cx| {
                if this.launcher_apps.is_empty() {
                    this.launcher_apps = apps;
                }
                if this.launcher_window.is_none() && this.launcher_pending_toggle.is_none() {
                    this.create_launcher(true, cx);
                }
            });
        })
        .detach();

        // Instant niri keyboard layout and workspace updates directly over the Niri Unix socket
        // (zero subprocesses, in-memory workspace state updates).
        {
            enum NiriEvent {
                Layouts {
                    names: Vec<String>,
                    idx: usize,
                    flag: String,
                },
                LayoutSwitched {
                    idx: usize,
                    flag: String,
                },
                Workspaces(Vec<WorkspaceInfo>),
            }
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<NiriEvent>();
            let _ = std::thread::Builder::new()
                .name("tybar-niri".to_string())
                .spawn(move || {
                    use std::io::{BufRead, BufReader, Write};

                    let process_line = |line: &str,
                                            names: &mut Vec<String>,
                                            workspaces: &mut Vec<WorkspaceInfo>|
                     -> bool {
                        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
                            return true;
                        };
                        if let Some(kl) = val
                            .get("KeyboardLayoutsChanged")
                            .and_then(|v| v.get("keyboard_layouts"))
                        {
                            *names = kl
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
                            let flag = names
                                .get(idx)
                                .map(|n| layout_name_to_flag(n))
                                .unwrap_or_else(|| "??".to_string());
                            return tx
                                .unbounded_send(NiriEvent::Layouts {
                                    names: names.clone(),
                                    idx,
                                    flag,
                                })
                                .is_ok();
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
                                            return true;
                                        }
                                    }
                                }
                                return tx
                                    .unbounded_send(NiriEvent::LayoutSwitched {
                                        idx,
                                        flag: layout_name_to_flag(name),
                                    })
                                    .is_ok();
                            }
                        } else if let Some(arr) = val
                            .get("WorkspacesChanged")
                            .and_then(|v| v.get("workspaces"))
                            .and_then(|v| v.as_array())
                        {
                            *workspaces = parse_niri_workspaces(arr);
                            return tx
                                .unbounded_send(NiriEvent::Workspaces(workspaces.clone()))
                                .is_ok();
                        } else if let Some(ev) = val.get("WorkspaceActivated") {
                            if let Some(id) = ev.get("id").and_then(|v| v.as_u64()) {
                                let focused = ev
                                    .get("focused")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(true);
                                if focused {
                                    for w in workspaces.iter_mut() {
                                        w.is_focused = w.id == id;
                                    }
                                    return tx
                                        .unbounded_send(NiriEvent::Workspaces(workspaces.clone()))
                                        .is_ok();
                                }
                            }
                        } else if let Some(ev) = val.get("WorkspaceActiveWindowChanged") {
                            if let Some(ws_id) = ev.get("workspace_id").and_then(|v| v.as_u64()) {
                                let has_win = ev
                                    .get("active_window_id")
                                    .map(|v| !v.is_null())
                                    .unwrap_or(false);
                                if let Some(w) = workspaces.iter_mut().find(|w| w.id == ws_id) {
                                    if w.has_windows != has_win {
                                        w.has_windows = has_win;
                                        return tx
                                            .unbounded_send(NiriEvent::Workspaces(
                                                workspaces.clone(),
                                            ))
                                            .is_ok();
                                    }
                                }
                            }
                        } else if let Some(ev) = val.get("WorkspaceUrgencyChanged") {
                            if let Some(ws_id) = ev.get("id").and_then(|v| v.as_u64()) {
                                let urgent =
                                    ev.get("urgent").and_then(|v| v.as_bool()).unwrap_or(false);
                                if let Some(w) = workspaces.iter_mut().find(|w| w.id == ws_id) {
                                    if w.is_urgent != urgent {
                                        w.is_urgent = urgent;
                                        return tx
                                            .unbounded_send(NiriEvent::Workspaces(
                                                workspaces.clone(),
                                            ))
                                            .is_ok();
                                    }
                                }
                            }
                        }
                        true
                    };

                    let mut names: Vec<String> = Vec::new();
                    let mut workspaces: Vec<WorkspaceInfo> = Vec::new();

                    if let Some(mut stream) = crate::language::connect_niri_socket() {
                        if stream.write_all(b"\"EventStream\"\n").is_ok()
                            && stream.flush().is_ok()
                        {
                            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                                if !process_line(&line, &mut names, &mut workspaces) {
                                    break;
                                }
                            }
                            return;
                        }
                    }

                    // Fallback to `niri msg --json event-stream` if direct socket connect failed.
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
                    if let Some(stdout) = child.stdout.take() {
                        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                            if !process_line(&line, &mut names, &mut workspaces) {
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
                            NiriEvent::Layouts { names, idx, flag } => {
                                this.keyboard_layouts = names;
                                this.keyboard_layout_idx = idx;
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
                            NiriEvent::LayoutSwitched { idx, flag } => {
                                this.keyboard_layout_idx = idx;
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

        // Listen on a local Unix socket so external hotkeys (e.g. niri) can ask tybar to toggle popups.
        {
            let (ipc_tx, mut ipc_rx) = futures::channel::mpsc::unbounded::<String>();
            let _ = std::thread::Builder::new()
                .name("tybar-ipc".to_string())
                .spawn(move || {
                    use std::io::{BufRead, BufReader};
                    use std::os::unix::net::UnixListener;

                    let path = crate::ipc_socket_path();
                    let _ = std::fs::remove_file(&path);
                    let listener = match UnixListener::bind(&path) {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("Failed to bind tybar IPC socket at {}: {e}", path.display());
                            return;
                        }
                    };
                    for stream in listener.incoming().flatten() {
                        let reader = BufReader::new(stream);
                        for line in reader.lines().map_while(Result::ok) {
                            let cmd = line.trim();
                            if !cmd.is_empty() && ipc_tx.unbounded_send(cmd.to_string()).is_err() {
                                return;
                            }
                        }
                    }
                });

            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some(cmd) = ipc_rx.next().await {
                    let ok = this
                        .update(cx, |this, cx| {
                            if cmd == "toggle-launcher" || cmd == "launcher" {
                                this.toggle_launcher_widget(cx);
                            } else if cmd == "toggle-clipboard" || cmd == "clipboard" {
                                this.toggle_clipboard_widget_at(None, cx);
                            } else if cmd == "toggle-recording" || cmd == "recording" || cmd == "record" {
                                this.toggle_recording_widget_at(None, cx);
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

        // XDG Desktop Portal FileChooser backend (routes Browse Files to Quickfiles)
        {
            let mut portal_rx = crate::portal::spawn_file_chooser_portal();
            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some(req) = portal_rx.next().await {
                    let config = match this.update(cx, |this, _| this.config.quickfiles.clone()) {
                        Ok(c) => c,
                        Err(_) => break,
                    };
                    let initial_path = req.initial_path;
                    let save = req.save;
                    let mut listing = cx
                        .background_executor()
                        .spawn(async move { Listing::initial_portal(config, initial_path, save) })
                        .await;
                    let open = this.update(cx, |this, cx| {
                        if let Some(handle) = this.quickfiles_window.take() {
                            let _ = handle.update(cx, |w, window, cx| w.start_close(window, cx));
                        }
                        let right_distance = this
                            .positions
                            .get("quickfiles")
                            .map(|p| p.right_distance)
                            .unwrap_or(120.0);
                        let (options, corners) = listing.portal_options(right_distance, cx);
                        let pick_tx = Some(req.tx);
                        cx.open_window(options, move |window, cx| {
                            cx.new(|cx| {
                                Quickfiles::new(
                                    listing,
                                    corners,
                                    HashSet::new(),
                                    pick_tx,
                                    save,
                                    window,
                                    cx,
                                )
                            })
                        })
                    });
                    if let Ok(task) = open {
                        if let Ok(handle) = task.await {
                            let _ = this.update(cx, |this, _| this.quickfiles_window = Some(handle));
                        }
                    }
                }
            })
            .detach();
        }

        // Instant NetworkManager + BlueZ status over a single system D-Bus connection (zero subprocesses)
        {
            let mut sys_rx = crate::sysmon::spawn_system_bus_monitor(bt_adapter_path);
            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some(event) = sys_rx.next().await {
                    match event {
                        crate::sysmon::SystemBusEvent::Network {
                            name,
                            connected,
                            signal,
                        } => {
                            let ok = this
                                .update(cx, |this, cx| {
                                    if this.state.network != name
                                        || this.state.network_connected != connected
                                        || this.state.network_signal != signal
                                    {
                                        this.state.network = name;
                                        this.state.network_connected = connected;
                                        this.state.network_signal = signal;
                                        cx.notify();
                                    }
                                })
                                .is_ok();
                            if !ok {
                                break;
                            }
                        }
                        crate::sysmon::SystemBusEvent::BluetoothChanged => {
                            let service = bt_status_service.clone();
                            let (powered, devices) = cx
                                .background_executor()
                                .spawn(async move {
                                    match service.lock() {
                                        Ok(service) => (service.is_powered(), service.get_devices()),
                                        Err(_) => (false, Vec::new()),
                                    }
                                })
                                .await;
                            let next = bluetooth_status_label(powered, &devices);
                            let ok = this
                                .update(cx, |this, cx| {
                                    if this.state.bt_status != next {
                                        this.state.bt_status = next;
                                        cx.notify();
                                    }
                                })
                                .is_ok();
                            if !ok {
                                break;
                            }
                        }
                    }
                }
            })
            .detach();
        }

        // Event-driven system tray updates (zero polling)
        if let Some(tray) = &this.tray_service {
            let mut tray_rx = tray.subscribe_items();
            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some(items) = tray_rx.next().await {
                    let ok = this
                        .update(cx, |this, cx| {
                            this.state.tray_items = items;
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            })
            .detach();
        }

        // Instant volume updates via `pactl subscribe` (initial read + event-driven only; zero idle polling)
        {
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<(u32, bool)>();
            let _ = std::thread::Builder::new()
                .name("tybar-audio".to_string())
                .spawn(move || {
                    use std::io::{BufRead, BufReader};
                    let mut last_vol = read_volume();
                    if tx.unbounded_send(last_vol).is_err() {
                        return;
                    }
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
                            if vol != last_vol {
                                last_vol = vol;
                                if tx.unbounded_send(vol).is_err() {
                                    break;
                                }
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

        // Lightweight 500ms scan of the downloads folder so new files shake the
        // topbar button and stay highlighted for a few seconds when the list opens.
        {
            let dir = crate::ui::quickfiles::downloads_directory(&this.config.quickfiles);
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<Vec<PathBuf>>();
            let _ = std::thread::Builder::new()
                .name("tybar-downloads".to_string())
                .spawn(move || {
                    let mut known =
                        crate::ui::quickfiles::snapshot_downloads(&dir).unwrap_or_default();
                    loop {
                        std::thread::sleep(Duration::from_millis(500));
                        let Ok(current) = crate::ui::quickfiles::snapshot_downloads(&dir) else {
                            continue;
                        };
                        let new_files: Vec<PathBuf> = current.difference(&known).cloned().collect();
                        known = current;
                        if !new_files.is_empty() && tx.unbounded_send(new_files).is_err() {
                            break;
                        }
                    }
                });
            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while let Some(paths) = rx.next().await {
                    let ok = this
                        .update(cx, |this, cx| {
                            if let Ok(mut new_downloads) = this.new_downloads.lock() {
                                for path in paths {
                                    new_downloads.insert(path);
                                }
                            }
                            this.quickfiles_shake_gen = this.quickfiles_shake_gen.wrapping_add(1);
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            })
            .detach();
        }

        // Lightweight 1s local tick (ZERO subprocesses, ZERO idle redraws):
        // Updates local clock via jiff, ticks quick timer, samples /proc/stat & /proc/meminfo
        // for hardware history, and notifies TopBar ONLY when a visible field actually changed.
        let initial_prev_cpu = this.prev_cpu;
        cx.spawn(async move |this, cx| {
            let mut prev_cpu = initial_prev_cpu;
            let mut first = true;
            loop {
                let poll_start = Instant::now();
                let (clock, cpu_pct, mem_pct, next_prev) = cx
                    .background_executor()
                    .spawn(async move {
                        let clock = crate::sysmon::read_local_clock();
                        let mut p = prev_cpu;
                        let cpu_pct = read_cpu_usage(&mut p);
                        let mem_pct = read_mem_usage();
                        (clock, cpu_pct, mem_pct, p)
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
                        let mut bar_dirty = false;

                        if this.state.clock != clock {
                            this.state.clock = clock;
                            bar_dirty = true;
                        }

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
                            bar_dirty = true;
                        }

                        let hw_changed =
                            this.state.cpu_pct != cpu_pct || this.state.mem_pct != mem_pct;
                        this.state.cpu_pct = cpu_pct;
                        this.state.mem_pct = mem_pct;
                        this.hardware_history
                            .push(cpu_pct, mem_pct, &this.state.power_watts);
                        if this.hardware_expanded && hw_changed {
                            bar_dirty = true;
                        }

                        if let Some(handle) = &this.hw_window {
                            let snapshot = this.hardware_snapshot();
                            let history = this.hardware_history.clone();
                            if handle
                                .update(cx, |w, _, cx| {
                                    w.update_stats(snapshot, history, cx);
                                })
                                .is_err()
                            {
                                this.hw_window = None;
                            }
                        }

                        // Sync updates count if an in-widget check/upgrade changed it.
                        if let Ok(guard) = this.updates_state.lock() {
                            if guard.fetched {
                                let count = guard.updates.len() as u32;
                                if this.state.updates != count {
                                    this.state.updates = count;
                                    bar_dirty = true;
                                }
                            }
                            if guard.needs_attention() {
                                bar_dirty = true;
                            }
                        }

                        this.prev_cpu = prev_cpu;
                        if bar_dirty {
                            cx.notify();
                        }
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

        // Lightweight 5s sysfs/statvfs poll (ZERO subprocesses, ZERO idle redraws unless changed):
        // battery, power watts, root disk usage.
        cx.spawn(async move |this, cx| {
            let mut first = true;
            loop {
                let poll_start = Instant::now();
                let ((pct, charging, plugged), disk_pct, power_watts) = cx
                    .background_executor()
                    .spawn(async move {
                        let bat = crate::battery::read_battery_sysfs();
                        let disk = crate::sysmon::read_root_disk_stats().2;
                        let power = crate::battery::read_power_watts_sysfs();
                        (bat, disk, power)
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
                        let bat_changed = this.state.battery_pct != pct
                            || this.state.battery_charging != charging
                            || this.state.battery_plugged != plugged;
                        let hw_changed = this.state.disk_pct != disk_pct
                            || this.state.power_watts != power_watts;
                        this.state.battery_pct = pct;
                        this.state.battery_charging = charging;
                        this.state.battery_plugged = plugged;
                        this.state.disk_pct = disk_pct;
                        this.state.power_watts = power_watts;
                        if bat_changed || (this.hardware_expanded && hw_changed) {
                            cx.notify();
                        }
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

        // Optional accent hue rotation (degrees/sec from config; 0 = disabled)
        cx.spawn(async move |_this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let speed = crate::config::rotate_accent_hue_speed();
            if speed > 0.0 {
                crate::config::rotate_accent_hue_step(speed * 0.05);
                let _ = cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();

        // Battery history poll (60s, immediate first sample)
        cx.spawn(async move |_this, cx| loop {
            cx.background_executor()
                .spawn(async move {
                    let (pct, _, _) = crate::battery::read_battery_sysfs();
                    crate::battery::append_sample(pct);
                })
                .await;
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
        })
        .detach();

        // Updates poll (15m, immediate first run; shares parsed list with UpdatesWidget)
        let updates_state_for_poll = this.updates_state.clone();
        cx.spawn(async move |this, cx| loop {
            let list = cx
                .background_executor()
                .spawn(async move { crate::ui::updates_window::fetch_pending_updates() })
                .await;
            let count = list.len() as u32;
            if let Ok(mut guard) = updates_state_for_poll.lock() {
                if matches!(guard.phase, crate::ui::updates_window::UpdatePhase::Idle) {
                    guard.updates = list;
                    guard.fetched = true;
                    guard.bump();
                }
            }
            let ok = this
                .update(cx, |this, cx| {
                    if this.state.updates != count {
                        this.state.updates = count;
                        cx.notify();
                    }
                })
                .is_ok();
            if !ok {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_secs(900))
                .await;
        })
        .detach();

        this
    }

    fn notify_swipe_widget(&mut self, target: PopupKind, cx: &mut Context<Self>) -> bool {
        match target {
            PopupKind::Network => {
                if let Some(h) = &self.wifi_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.wifi_window = None;
                }
            }
            PopupKind::Bluetooth => {
                if let Some(h) = &self.bt_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.bt_window = None;
                }
            }
            PopupKind::Hardware => {
                if let Some(h) = &self.hw_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.hw_window = None;
                }
            }
            PopupKind::Clock => {
                if let Some(h) = &self.time_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.time_window = None;
                }
            }
            PopupKind::Quickfiles => {
                if let Some(h) = &self.quickfiles_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.quickfiles_window = None;
                }
            }
            PopupKind::Clipboard => {
                if let Some(h) = &self.clipboard_window {
                    return h
                        .update(cx, |w, _, cx| {
                            if w.is_open() {
                                cx.notify();
                            }
                            w.is_open()
                        })
                        .unwrap_or(false);
                }
            }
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
            }
            PopupKind::Updates => {
                if let Some(h) = &self.updates_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.updates_window = None;
                }
            }
            PopupKind::Battery => {
                if let Some(h) = &self.battery_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.battery_window = None;
                }
            }
            PopupKind::Theme => {
                if let Some(h) = &self.theme_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.theme_window = None;
                }
            }
            PopupKind::AppMenu => {
                if let Some(h) = self.launcher_window {
                    return h.update(cx, |w, _, cx| {
                        if w.is_open() {
                            cx.notify();
                        }
                        w.is_open()
                    }).unwrap_or(false);
                }
            }
            PopupKind::Language => {
                if let Some(h) = &self.language_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.language_window = None;
                }
            }
            PopupKind::Exit => {
                if let Some(h) = &self.power_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.power_window = None;
                }
            }
            PopupKind::Audio => {
                if let Some(h) = &self.sound_window {
                    if h.update(cx, |_, _, cx| cx.notify()).is_ok() {
                        return true;
                    }
                    self.sound_window = None;
                }
            }
        }
        false
    }

    fn close_swipe_widget(&mut self, target: PopupKind, cx: &mut Context<Self>) {
        match target {
            PopupKind::Network => {
                if let Some(h) = self.wifi_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Bluetooth => {
                if let Some(h) = self.bt_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Hardware => {
                if let Some(h) = self.hw_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Clock => {
                if let Some(h) = self.time_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Quickfiles => {
                if let Some(h) = self.quickfiles_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Clipboard => {
                if let Some(h) = self.clipboard_window {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Recording => {
                if let Some(h) = self.recording_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Updates => {
                if let Some(h) = self.updates_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Battery => {
                if let Some(h) = self.battery_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Theme => {
                if let Some(h) = self.theme_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::AppMenu => {
                if let Some(h) = self.launcher_window {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Language => {
                if let Some(h) = self.language_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Exit => {
                if let Some(h) = self.power_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
            PopupKind::Audio => {
                if let Some(h) = self.sound_window.take() {
                    let _ = h.update(cx, |w, window, cx| w.start_close(window, cx));
                }
            }
        }
    }

    fn open_swipe_widget(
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

    fn record_position(
        &mut self,
        name: &str,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> ElementPosition {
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
        let snapshot = self.positions.clone();
        cx.background_executor()
            .spawn(async move {
                write_positions_file(&snapshot);
            })
            .detach();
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

        let pos = self.record_position("bluetooth", event, cx);
        let bluetooth_service = self.bluetooth_service.clone();
        let bt_enabled = self.config.enable_bluetooth_functionality;

        cx.spawn_in(window, async move |this, cx| {
            let service_for_bg = bluetooth_service.clone();
            let (powered, devices) = cx
                .background_executor()
                .spawn(async move {
                    service_for_bg
                        .lock()
                        .map(|service| (service.is_powered(), service.get_devices()))
                        .unwrap_or((false, Vec::new()))
                })
                .await;

            let open_task = this.update_in(cx, |this, window, cx| {
                if this.bt_window.is_some() {
                    return None;
                }
                let content_width = crate::bluetooth_widget_width(&devices, window);
                let (right_margin, corners) =
                    right_aligned_placement(pos.right_distance, content_width);
                let options = crate::build_bluetooth_window_options(
                    &this.config,
                    cx,
                    Some(right_margin),
                    corners,
                    devices.len(),
                    content_width,
                );
                let bluetooth_service = bluetooth_service.clone();
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        BluetoothWidget::new(
                            window,
                            cx,
                            bluetooth_service,
                            bt_enabled,
                            powered,
                            devices,
                            corners,
                        )
                    })
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| {
                        this.bt_window = Some(handle);
                    });
                }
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

    fn create_launcher(&mut self, hidden: bool, cx: &mut Context<Self>) {
        let initial_apps = self.launcher_apps.clone();
        let (mut options, _) = crate::build_launcher_window_options(cx, &initial_apps);
        let (start, ready) = if hidden {
            let WindowKind::LayerShell(layer) = &mut options.kind else { return };
            layer.keyboard_interactivity = KeyboardInteractivity::None;
            options.focus = false;
            let (send, receive) = futures::channel::oneshot::channel();
            (LauncherStart::Prewarm(send), Some(receive))
        } else {
            (LauncherStart::Cold, None)
        };
        self.launcher_pending_toggle = Some(false);
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| LauncherWidget::new(window, cx, initial_apps, start))
        });
        cx.spawn(async move |this, cx| {
            let mut handle = open_task.await.ok();
            if let Some(ready) = ready {
                if ready.await.is_err() {
                    handle = None;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.launcher_window = handle;
                if this.launcher_pending_toggle.take() == Some(true) {
                    this.toggle_launcher_widget(cx);
                }
            });
        })
        .detach();
    }

    // A button press can unfocus the launcher before GPUI delivers mouse-down.
    // Treat an in-flight close as part of this click, even for a long press.
    fn dismiss_visible_launcher(&self, cx: &mut Context<Self>) -> bool {
        self.launcher_window.is_some_and(|handle| {
            handle.update(cx, |widget, window, cx| {
                if widget.is_hidden() {
                    return false;
                }
                widget.start_close(window, cx);
                true
            }).unwrap_or(false)
        })
    }

    fn toggle_launcher_widget(&mut self, cx: &mut Context<Self>) {
        if let Some(toggle) = &mut self.launcher_pending_toggle {
            *toggle = !*toggle;
            return;
        }
        if let Some(handle) = self.launcher_window {
            let apps = &self.launcher_apps;
            match handle.update(cx, |widget, window, cx| {
                if widget.is_open() {
                    widget.start_close(window, cx);
                    return true;
                }
                let (target_w, target_h) = crate::ui::launcher_window::launcher_target_window_size(
                    apps,
                    "",
                    0,
                    PopupCorners::Both,
                    window,
                    cx,
                );
                window.resize(gpui::size(px(target_w), px(target_h)));
                window.set_layer_popup_visible(true);
                window.replace_root(cx, |window, cx| {
                    LauncherWidget::new(window, cx, apps.clone(), LauncherStart::Reopen)
                });
                false
            }) {
                Ok(true) => return,
                Ok(false) => {}
                Err(_) => self.launcher_window = None,
            }
        }

        if self.launcher_window.is_none() {
            self.create_launcher(false, cx);
        }

        let refresh_task = cx.background_executor().spawn(async move {
            crate::launcher::load_applications()
                .into_iter()
                .map(Arc::new)
                .collect::<Vec<_>>()
        });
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

        let (layouts, current_idx) = if !self.keyboard_layouts.is_empty() {
            (self.keyboard_layouts.clone(), self.keyboard_layout_idx)
        } else {
            match crate::language::read_keyboard_layouts() {
                Some(s) => (s.names, s.current_idx),
                None => (Vec::new(), 0),
            }
        };
        let pos = self.record_position("language", event, cx);
        let (left_margin, corners) =
            left_aligned_placement(pos.click_x, language_widget_width(layouts.len()));
        let blocked = crate::language::load_blocked_languages();
        let (options, widget_height) =
            crate::build_language_window_options(cx, left_margin, corners, layouts.len());

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| {
                LanguageWidget::new(
                    window,
                    cx,
                    layouts,
                    current_idx,
                    blocked,
                    widget_height,
                    corners,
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

    fn toggle_theme_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.theme_window.take() {
            if handle
                .update(cx, |widget, window, cx| {
                    widget.start_close(window, cx);
                })
                .is_ok()
            {
                return;
            }
        }

        let pos = self.record_position("theme", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, crate::ui::theme_window::THEME_WIDTH);

        cx.spawn_in(window, async move |this, cx| {
            let open_task = this.update_in(cx, |this, _window, cx| {
                if this.theme_window.is_some() {
                    return None;
                }
                let options = crate::build_theme_window_options(cx, Some(right_margin), corners);
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| crate::ui::theme_window::ThemeWindow::new(corners, window, cx))
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| {
                        this.theme_window = Some(handle);
                    });
                }
            }
        })
        .detach();
    }

    fn toggle_battery_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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

        let pos = self.record_position("battery", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, BATTERY_WIDGET_WIDTH);
        let pct = self.state.battery_pct;
        let charging = self.state.battery_charging;
        let plugged = self.state.battery_plugged;

        cx.spawn_in(window, async move |this, cx| {
            let samples = cx
                .background_executor()
                .spawn(async move { Arc::new(crate::battery::load_last_24h()) })
                .await;

            let open_task = this.update_in(cx, |this, _window, cx| {
                if this.battery_window.is_some() {
                    return None;
                }
                let options = crate::build_battery_window_options(cx, Some(right_margin), corners);
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        BatteryWidget::new(window, cx, samples, pct, charging, plugged, corners)
                    })
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| {
                        this.battery_window = Some(handle);
                    });
                }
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

        let pos = self.record_position("hardware", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, HARDWARE_WIDGET_WIDTH);
        let options = crate::build_hardware_window_options(cx, Some(right_margin), corners);
        let snapshot = self.hardware_snapshot();
        let history = self.hardware_history.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| HardwareWidget::new(window, cx, snapshot, history, corners))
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

        let pos = self.record_position("network", event, cx);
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
                let (left_margin, corners) = left_aligned_placement(pos.click_x, content_width);
                let options = crate::build_wifi_window_options(
                    &this.config,
                    cx,
                    left_margin,
                    corners,
                    networks.len(),
                    content_width,
                );
                let wifi_service = wifi_service.clone();
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        WifiWidget::new(window, cx, wifi_service, enabled, networks, corners)
                    })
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

        let (right_margin, corners) = if let Some(pos) = self.positions.get("clock") {
            right_aligned_placement(pos.right_distance, TIME_WIDGET_WIDTH)
        } else {
            (24.0, PopupCorners::Both)
        };
        let options = crate::build_time_window_options(cx, Some(right_margin), corners);
        let timer = self.timer_state.clone();
        let world_tz = self.world_clock_tz.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TimeWidget::new(window, cx, timer, world_tz, corners, false))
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

        let pos = self.record_position("clock", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, TIME_WIDGET_WIDTH);
        let options = crate::build_time_window_options(cx, Some(right_margin), corners);
        let timer = self.timer_state.clone();
        let world_tz = self.world_clock_tz.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| TimeWidget::new(window, cx, timer, world_tz, corners, true))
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

    fn take_new_downloads(&self) -> HashSet<PathBuf> {
        self.new_downloads
            .lock()
            .map(|mut new_downloads| std::mem::take(&mut *new_downloads))
            .unwrap_or_default()
    }

    fn toggle_quickfiles(&mut self, event: &MouseDownEvent, browse: bool, window: &Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.quickfiles_window.take() {
            if handle.update(cx, |w, window, cx| {
                w.start_close(window, cx);
                w.browse == browse
            }).unwrap_or(false) {
                return;
            }
        }
        let new_downloads = if browse {
            HashSet::new()
        } else {
            self.take_new_downloads()
        };
        let pos = self.record_position("quickfiles", event, cx);
        let config = self.config.quickfiles.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut listing = cx.background_executor().spawn(async move {
                Listing::initial(config, browse)
            }).await;
            let open = this.update_in(cx, |this, window, cx| {
                if this.quickfiles_window.is_some() {
                    return None;
                }
                let (options, corners) = listing.options(pos.right_distance, window, cx);
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(|cx| Quickfiles::new(listing, corners, new_downloads, None, false, window, cx))
                }))
            });
            if let Ok(Some(open)) = open {
                if let Ok(handle) = open.await {
                    let _ = this.update(cx, |this, _| this.quickfiles_window = Some(handle));
                }
            }
        }).detach();
    }

    fn create_clipboard(
        &mut self,
        hidden: bool,
        right_distance: f32,
        cx: &mut Context<Self>,
    ) {
        let initial_items = self.clipboard_items.clone();
        let display_h = cx
            .primary_display()
            .or_else(|| cx.displays().into_iter().next())
            .map(|d| f32::from(d.bounds().size.height))
            .unwrap_or(1080.0);
        let max_height = (display_h - 64.0).max(200.0);
        let (right_margin, corners) = right_aligned_placement(right_distance, CLIPBOARD_WIDTH);
        let widget_height = clipboard_widget_height(initial_items.len(), max_height);
        let spec = PopupWindowSpec {
            namespace: "tybar-clipboard",
            app_id: "tybar-clipboard",
            content_width: CLIPBOARD_WIDTH + CLIPBOARD_PREVIEW_WIDTH + CLIPBOARD_DIVIDER_HEIGHT,
            height: widget_height,
            corners,
            horizontal: PopupHorizontal::Right {
                margin: right_margin,
            },
            layer: Layer::Top,
            is_resizable: false,
        };
        let options = build_popup_window_options(cx, spec);
        let (ready_tx, ready_rx) = futures::channel::oneshot::channel();
        self.clipboard_pending_toggle = Some(false);
        let open_task = cx.open_window(options, move |window, cx| {
            let start = if hidden {
                ClipboardStart::Prewarm(ready_tx)
            } else {
                drop(ready_tx);
                ClipboardStart::Cold
            };
            cx.new(move |cx| {
                ClipboardWidget::new(
                    window,
                    cx,
                    initial_items,
                    CLIPBOARD_WIDTH,
                    max_height,
                    corners,
                    start,
                )
            })
        });
        cx.spawn(async move |this, cx| {
            let handle = open_task.await.ok();
            if hidden && handle.is_some() {
                let _ = ready_rx.await;
            }
            let _ = this.update(cx, |this, cx| {
                this.clipboard_window = handle;
                if this.clipboard_pending_toggle.take() == Some(true) {
                    this.toggle_clipboard_widget_at(None, cx);
                }
            });
        })
        .detach();
    }

    fn toggle_recording_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.toggle_recording_widget_at(Some(event), cx);
    }

    fn toggle_recording_widget_at(
        &mut self,
        event: Option<&MouseDownEvent>,
        cx: &mut Context<Self>,
    ) {
        if let Some(toggle) = &mut self.recording_pending_toggle {
            *toggle = !*toggle;
            return;
        }

        if let Some(handle) = self.recording_window.take() {
            match handle.update(cx, |widget, window, cx| {
                if widget.is_open() {
                    widget.start_close(window, cx);
                    true
                } else {
                    false
                }
            }) {
                Ok(true) => return,
                Ok(false) | Err(_) => {}
            }
        }

        let right_distance = if let Some(ev) = event {
            self.record_position("recording", ev, cx).right_distance
        } else {
            self.pill_bounds
                .lock()
                .ok()
                .and_then(|map| map.get(&PopupKind::Recording).copied())
                .map(|b| (self.bar_width - b.origin.x.as_f32() - b.size.width.as_f32()).max(0.0))
                .unwrap_or(24.0)
        };

        let display_h = cx
            .primary_display()
            .or_else(|| cx.displays().into_iter().next())
            .map(|d| f32::from(d.bounds().size.height))
            .unwrap_or(1080.0);
        let max_height = (display_h - 64.0).max(200.0);

        let is_rec = crate::recorder::is_recording();
        let has_last = crate::recorder::last_recording_path().is_some();
        let widget_height = recording_widget_height(is_rec, false, has_last, max_height);
        let (right_margin, corners) =
            right_aligned_placement(right_distance, RECORDING_WIDGET_WIDTH);
        let spec = PopupWindowSpec {
            namespace: "tybar-recording",
            app_id: "tybar-recording",
            content_width: RECORDING_WIDGET_WIDTH,
            height: widget_height,
            corners,
            horizontal: PopupHorizontal::Right {
                margin: right_margin,
            },
            layer: Layer::Top,
            is_resizable: false,
        };
        let options = build_popup_window_options(cx, spec);
        self.recording_pending_toggle = Some(false);
        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                RecordingWidget::new(
                    window,
                    cx,
                    Vec::new(),
                    widget_height,
                    max_height,
                    corners,
                )
            })
        });
        cx.spawn(async move |this, cx| {
            let handle = open_task.await.ok();
            let _ = this.update(cx, |this, cx| {
                this.recording_window = handle;
                let pending = this.recording_pending_toggle.take();
                if handle.is_some() && pending == Some(true) {
                    this.toggle_recording_widget_at(None, cx);
                }
            });
            let Some(handle) = handle else {
                return;
            };
            let monitors = cx
                .background_executor()
                .spawn(async move { crate::recorder::list_monitors() })
                .await;
            let _ = handle.update(cx, |w, _window, cx| {
                w.set_monitors(monitors, cx);
            });
        })
        .detach();
    }

    fn toggle_clipboard_widget(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.toggle_clipboard_widget_at(Some(event), cx);
    }

    fn toggle_clipboard_widget_at(
        &mut self,
        event: Option<&MouseDownEvent>,
        cx: &mut Context<Self>,
    ) {
        if let Some(toggle) = &mut self.clipboard_pending_toggle {
            *toggle = !*toggle;
            return;
        }

        let right_distance = if let Some(ev) = event {
            self.record_position("clipboard", ev, cx).right_distance
        } else if let Some(bounds) = self
            .pill_bounds
            .lock()
            .ok()
            .and_then(|map| map.get(&PopupKind::Clipboard).copied())
        {
            let vp_w = cx
                .primary_display()
                .or_else(|| cx.displays().into_iter().next())
                .map(|d| f32::from(d.bounds().size.width))
                .unwrap_or(1920.0);
            (vp_w - f32::from(bounds.right())).max(0.0)
        } else {
            24.0
        };

        let display_h = cx
            .primary_display()
            .or_else(|| cx.displays().into_iter().next())
            .map(|d| f32::from(d.bounds().size.height))
            .unwrap_or(1080.0);
        let max_height = (display_h - 64.0).max(200.0);
        let (_right_margin, corners) = right_aligned_placement(right_distance, CLIPBOARD_WIDTH);

        if let Some(handle) = self.clipboard_window {
            let items = self.clipboard_items.clone();
            match handle.update(cx, |widget, window, cx| {
                if widget.is_open() {
                    widget.start_close(window, cx);
                    return true;
                }
                let target_w = CLIPBOARD_WIDTH
                    + CLIPBOARD_PREVIEW_WIDTH
                    + CLIPBOARD_DIVIDER_HEIGHT
                    + corners.extra_width();
                let target_h = clipboard_widget_height(items.len(), max_height);
                window.resize(gpui::size(px(target_w), px(target_h)));
                window.set_layer_popup_visible(true);
                window.replace_root(cx, |window, cx| {
                    ClipboardWidget::new(
                        window,
                        cx,
                        items,
                        CLIPBOARD_WIDTH,
                        max_height,
                        corners,
                        ClipboardStart::Reopen,
                    )
                });
                false
            }) {
                Ok(true) => return,
                Ok(false) => {
                    // Refresh items asynchronously while the popup is already visible.
                    let handle_copy = handle;
                    cx.spawn(async move |this, cx| {
                        let fresh = cx
                            .background_executor()
                            .spawn(async move {
                                crate::clipboard::query_clipboard(
                                    "",
                                    crate::clipboard::DEFAULT_CLIPBOARD_LIMIT,
                                )
                            })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.clipboard_items = fresh.clone();
                            let _ = handle_copy.update(cx, |w, _, cx| {
                                w.set_items(fresh, cx);
                            });
                        });
                    })
                    .detach();
                    return;
                }
                Err(_) => self.clipboard_window = None,
            }
        }

        if self.clipboard_window.is_none() {
            self.create_clipboard(false, right_distance, cx);
        }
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

        let pos = self.record_position("updates", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, UPDATES_WIDGET_WIDTH);
        let initial_count = {
            let guard = self.updates_state.lock().unwrap();
            if guard.fetched {
                guard.updates.len()
            } else {
                self.state.updates as usize
            }
        };
        let options =
            crate::build_updates_window_options(cx, initial_count, Some(right_margin), corners);
        let shared_state = self.updates_state.clone();

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| UpdatesWidget::new(window, cx, shared_state, corners))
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

        let pos = self.record_position("exit", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, POWER_WIDGET_WIDTH);
        let has_kbd = crate::brightness::BrightnessService::has_kbd_brightness();
        let options =
            crate::build_power_window_options(cx, Some(right_margin), corners, has_kbd);

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(move |cx| PowerWidget::new(window, cx, corners, has_kbd))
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

    fn toggle_sound_widget(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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

        let pos = self.record_position("audio", event, cx);
        let (right_margin, corners) =
            right_aligned_placement(pos.right_distance, SOUND_WIDGET_WIDTH);
        let initial_vol = self.state.volume_pct as f64;
        let initial_muted = self.state.volume_muted;

        cx.spawn_in(window, async move |this, cx| {
            let (sinks, sources) = cx
                .background_executor()
                .spawn(async move {
                    let sinks = crate::audio::AudioService::list_sinks().unwrap_or_default();
                    let sources = crate::audio::AudioService::list_sources().unwrap_or_default();
                    (sinks, sources)
                })
                .await;

            let open_task = this.update_in(cx, |this, _window, cx| {
                if this.sound_window.is_some() {
                    return None;
                }
                let options = crate::build_sound_window_options(
                    cx,
                    Some(right_margin),
                    corners,
                    sinks.len(),
                    sources.len(),
                );
                Some(cx.open_window(options, move |window, cx| {
                    cx.new(move |cx| {
                        SoundWidget::new(
                            window,
                            cx,
                            sinks,
                            sources,
                            initial_vol,
                            initial_muted,
                            corners,
                        )
                    })
                }))
            });

            if let Ok(Some(open_task)) = open_task {
                if let Ok(handle) = open_task.await {
                    let _ = this.update(cx, |this, _| {
                        this.sound_window = Some(handle);
                    });
                }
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

        let menu_width = 220.0_f32;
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
        let (right_margin, corners) =
            right_aligned_placement((bar_width - menu.x).max(0.0), menu_width);

        let options = build_popup_window_options(
            cx,
            PopupWindowSpec {
                namespace: "tybar-tray-menu",
                app_id: "tybar-tray-menu",
                content_width: menu_width,
                height: menu_height,
                corners,
                horizontal: PopupHorizontal::Right {
                    margin: right_margin,
                },
                layer: Layer::Overlay,
                is_resizable: false,
            },
        );

        let open_task = cx.open_window(options, move |window, cx| {
            cx.new(|_| TrayMenuPopup {
                menu,
                tray_service,
                hovered_id: None,
                was_hovered: false,
                popup: PopupLifecycle::new(window, corners),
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
        let fg = crate::config::text_color();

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

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !window.is_window_hovered() && self.hovered.is_some() {
            self.hovered = None;
        }

        let s = &self.state;

        // Left: Arch logo button
        let arch = self
            .module_pill("arch", Some(("icons/arch.svg", crate::config::arch_logo_rgb())), "", 15.0, cx)
            .mr(px(0.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.record_position("arch", event, cx);
                    if !this.dismiss_visible_launcher(cx) {
                        this.toggle_launcher_widget(cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("arch", event, cx);
                    spawn_detached("niri", &["msg", "action", "show-hotkey-overlay"]);
                }),
            );

        // Center: app menu (no icon)
        let appmenu = self
            .module_pill("appmenu", None, "", 15.0, cx)
            .min_w(px(120.))
            .h(px(BAR_HEIGHT))
            .mr(px(0.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.launcher_click_armed = !this.dismiss_visible_launcher(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.launcher_click_armed = false),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, _, cx| {
                    if std::mem::take(&mut this.launcher_click_armed) && this.swipe_target.is_none() {
                        this.toggle_launcher_widget(cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("appmenu", event, cx);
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
            .on_scroll(cx.listener(|_, event: &ScrollEvent, _, cx| {
                let delta_y = event.delta.pixel_delta(px(16.)).y.as_f32();
                if delta_y > 0.0 {
                    cx.background_executor()
                        .spawn(async move {
                            if !crate::language::niri_send_action("{\"FocusWorkspaceUp\":{}}") {
                                spawn_detached("niri", &["msg", "action", "focus-workspace-up"]);
                            }
                        })
                        .detach();
                } else if delta_y < 0.0 {
                    cx.background_executor()
                        .spawn(async move {
                            if !crate::language::niri_send_action("{\"FocusWorkspaceDown\":{}}") {
                                spawn_detached("niri", &["msg", "action", "focus-workspace-down"]);
                            }
                        })
                        .detach();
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
                let mut h = crate::config::highlight_color();
                h.a = 0.25;
                h
            } else if is_hovered {
                rgba(0xffffff1a)
            } else {
                rgba(0x00000000)
            };
            let fg_color = crate::config::workspace_text_color();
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
                        let changed = if *hovered {
                            if this.hovered.as_deref() != Some(ws_key_hover.as_str()) {
                                this.hovered = Some(ws_key_hover.clone());
                                true
                            } else {
                                false
                            }
                        } else if this.hovered.as_deref() == Some(ws_key_hover.as_str()) {
                            this.hovered = None;
                            true
                        } else {
                            false
                        };
                        if changed {
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            cx.background_executor()
                                .spawn(async move {
                                    let action = format!(
                                        "{{\"FocusWorkspace\":{{\"reference\":{{\"Index\":{idx}}}}}}}"
                                    );
                                    if !crate::language::niri_send_action(&action) {
                                        let mut cmd = niri_cmd();
                                        let _ = cmd
                                            .args([
                                                "msg",
                                                "action",
                                                "focus-workspace",
                                                &idx.to_string(),
                                            ])
                                            .stdin(Stdio::null())
                                            .stdout(Stdio::null())
                                            .stderr(Stdio::null())
                                            .spawn();
                                    }
                                })
                                .detach();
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
            let icon_color = rgb(crate::config::wifi_icon_rgb());
            let mut dim_color = icon_color;
            dim_color.a = 0x38 as f32 / 255.0;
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
                            .text_color(dim_color),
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
                                        .text_color(icon_color),
                                ),
                        )
                    });
            }
            self.module_pill("network", None, "", 14.0, cx)
                .gap(px(8.))
                .child(wifi_icon_el)
                .child(s.network.clone())
        } else {
            self.module_pill("network", Some(("icons/wifi.svg", crate::config::wifi_icon_rgb())), "Disconnected", 14.0, cx)
        }
        .text_color(crate::config::wifi_text_color())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event, window, cx| {
                this.toggle_wifi_widget(event, window, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event, _, cx| {
                this.record_position("network", event, cx);
                spawn_detached("nm-applet", &[]);
            }),
        );

        // Right: system tray
        let show_tray_outline =
            !s.tray_items.is_empty() && crate::config::tray_outline_enabled();
        let mut tray_row = div()
            .id("tray")
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .px(px(4.))
            .when(show_tray_outline, |el| el.py(px(2.)));

        if show_tray_outline {
            let corner_color = crate::config::text_color_alpha(0x44);
            let corner_size = 9.0;
            let corner_radius = 5.0;
            let corner = |top: bool, left: bool| {
                let mut c = div()
                    .absolute()
                    .w(px(corner_size))
                    .h(px(corner_size))
                    .border_color(corner_color);
                if top {
                    c = c.top_0().border_t_1();
                } else {
                    c = c.bottom_0().border_b_1();
                }
                if left {
                    c = c.left_0().border_l_1();
                } else {
                    c = c.right_0().border_r_1();
                }
                c = match (top, left) {
                    (true, true) => c.rounded_tl(px(corner_radius)),
                    (true, false) => c.rounded_tr(px(corner_radius)),
                    (false, true) => c.rounded_bl(px(corner_radius)),
                    (false, false) => c.rounded_br(px(corner_radius)),
                };
                c
            };
            tray_row = tray_row
                .child(corner(true, true))
                .child(corner(true, false))
                .child(corner(false, true))
                .child(corner(false, false));
        }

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
                    .text_color(crate::config::text_color())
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
                                let menu_rx = tray.context_menu(&key_right, x, y);
                                let bar_width = this.bar_width;
                                cx.spawn(async move |this, cx| {
                                    if let Ok(menu) = menu_rx.await {
                                        let _ = this.update(cx, |this, cx| {
                                            this.open_tray_menu(menu, bar_width, cx);
                                        });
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
        let updates_alerting = self.updates_state.lock().unwrap().needs_attention();
        let updates_base = self
            .module_pill(
                "updates",
                Some(("icons/download.svg", crate::config::updates_rgb())),
                s.updates.to_string(),
                14.0,
                cx,
            )
            .gap(px(2.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.toggle_updates_widget(event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("updates", event, cx);
                    spawn_detached("pamac-manager", &[]);
                }),
            );
        let updates = if updates_alerting {
            updates_base
                .text_color(crate::config::danger_color())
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
            ("icons/audio-volume-high.svg", crate::config::audio_rgb())
        };
        let audio = self
            .module_pill(
                "audio",
                Some((vol_icon, vol_color)),
                format!("{}%", s.volume_pct),
                14.0,
                cx,
            )
            .gap(px(2.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.toggle_sound_widget(event, window, cx);
                }),
            );

        // Right: bluetooth (blue icon, white text; spawns bluetooth-widget centered under the clicked icon)
        let bluetooth = self
            .module_pill(
                "bluetooth",
                Some(("icons/bluetooth.svg", crate::config::bluetooth_rgb())),
                s.bt_status.clone(),
                14.0,
                cx,
            )
            .gap(px(1.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.toggle_bluetooth_widget(event, window, cx);
                }),
            );

        // Right: battery (colored icon, white text)
        let (bat_icon, bat_color) = if s.battery_charging || s.battery_plugged {
            ("icons/battery-charging.svg", crate::config::get_color(crate::config::ColorKey::Success) >> 8)
        } else if s.battery_pct <= 20 {
            ("icons/battery.svg", crate::config::get_color(crate::config::ColorKey::Danger) >> 8)
        } else if s.battery_pct <= 40 || s.battery_pct <= 60 {
            ("icons/battery.svg", crate::config::get_color(crate::config::ColorKey::Power) >> 8)
        } else {
            ("icons/battery.svg", crate::config::get_color(crate::config::ColorKey::Success) >> 8)
        };
        let battery = self
            .module_pill(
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
                cx.listener(|this, event, window, cx| {
                    this.toggle_battery_widget(event, window, cx);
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
                        .text_color(crate::config::hardware_color())
                        .text_color(crate::config::text_color())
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
                    .border_color(crate::config::secondary_accent_color_alpha(0x55))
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
                .child(hw_chip("C", format!("{}%", s.cpu_pct), crate::config::cpu_color()))
                .child(hw_chip("M", format!("{}%", s.mem_pct), crate::config::memory_color()))
                .child(hw_chip("D", format!("{}%", s.disk_pct), crate::config::disk_color()))
                .child(hw_chip("P", s.power_watts.clone(), crate::config::power_color()))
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
                        this.record_position("hardware", event, cx);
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
                        .text_color(crate::config::clock_color()),
                )
                .child(track_pill_bounds(PopupKind::Hardware, self.pill_bounds.clone())),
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
                cx.listener(|this, event, _, cx| {
                    this.timer_alerting = false;
                    stop_timer_sound(&this.timer_sound_child);
                    this.record_position("clock", event, cx);
                    spawn_detached("tytimers", &[]);
                }),
            );
        let clock = if clock_alerting {
            clock_base
                .text_color(crate::config::danger_color())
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
            clock_base
                .text_color(crate::config::time_text_color())
                .into_any_element()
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
                    .text_color(crate::config::power_button_color()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    this.toggle_power_widget(event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    this.record_position("exit", event, cx);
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
        let quickfiles_pill = self.module_pill("quickfiles", Some(("icons/quickfiles.svg", crate::config::quickfiles_rgb())), "", 14., cx)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, window, cx| {
                this.toggle_quickfiles(event, false, window, cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event, window, cx| {
                this.toggle_quickfiles(event, true, window, cx);
            }));
        let quickfiles: gpui::AnyElement = if self.quickfiles_shake_gen > 0 {
            quickfiles_pill
                .with_animation(
                    ("quickfiles-shake", self.quickfiles_shake_gen),
                    Animation::new(Duration::from_millis(800)),
                    |el, delta| {
                        let shake_t = (delta * 800.0 / 520.0).min(1.0);
                        let offset =
                            (shake_t * 4.0 * std::f32::consts::TAU).sin() * (1.0 - shake_t) * 5.0;
                        let wave = (delta * 2.0 * std::f32::consts::TAU).sin().abs();
                        let alpha = (0.18 + wave * 0.42).clamp(0.0, 1.0);
                        let bg = crate::config::color_alpha(
                            crate::config::ColorKey::Quickfiles,
                            (alpha * 255.0).round() as u8,
                        );
                        el.left(px(offset)).bg(bg)
                    },
                )
                .into_any_element()
        } else {
            quickfiles_pill.into_any_element()
        };
        elements.insert("quickfiles", quickfiles);
        let clipboard_pill = self
            .module_pill(
                "clipboard",
                Some(("icons/clipboard.svg", crate::config::accent_rgb())),
                "",
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _window, cx| {
                    this.toggle_clipboard_widget(event, cx);
                }),
            );
        elements.insert("clipboard", clipboard_pill.into_any_element());
        let recording_active = crate::recorder::is_recording();
        let recording_icon_color = if recording_active {
            let c = crate::config::danger_color();
            (((c.r * 255.0).round() as u32) << 16)
                | (((c.g * 255.0).round() as u32) << 8)
                | ((c.b * 255.0).round() as u32)
        } else {
            crate::config::accent_rgb()
        };
        let recording_pill = self
            .module_pill(
                "recording",
                Some(("icons/camera-video.svg", recording_icon_color)),
                if recording_active { "REC" } else { "" },
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _window, cx| {
                    this.toggle_recording_widget(event, cx);
                }),
            );
        elements.insert("recording", recording_pill.into_any_element());
        elements.insert("updates", updates.into_any_element());
        elements.insert("audio", audio.into_any_element());
        elements.insert("bluetooth", bluetooth.into_any_element());
        elements.insert("battery", battery.into_any_element());
        elements.insert("hardware", hardware.into_any_element());
        elements.insert("clock", clock.into_any_element());
        let theme_pill = self
            .module_pill(
                "theme",
                Some(("icons/settings.svg", crate::config::accent_rgb())),
                "",
                14.,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.toggle_theme_widget(event, window, cx);
                }),
            );
        elements.insert("theme", theme_pill.into_any_element());
        elements.insert("exit", exit.into_any_element());

        let element_padding = self.config.element_padding.max(0.0);
        let mut left_row = div().flex().flex_row().items_center().gap(px(element_padding));
        for name in &self.config.layout.left {
            if let Some(el) = elements.remove(name.as_str()) {
                left_row = left_row.child(el);
            }
        }

        let mut center_row = div().flex().flex_row().items_center().gap(px(element_padding));
        for name in &self.config.layout.center {
            if let Some(el) = elements.remove(name.as_str()) {
                center_row = center_row.child(el);
            }
        }

        let mut right_row = div().flex().flex_row().items_center().gap(px(element_padding));
        for name in &self.config.layout.right {
            if let Some(el) = elements.remove(name.as_str()) {
                right_row = right_row.child(el);
            }
        }

        let bar = cx.entity();
        let swipe_handlers = gpui::canvas(
            |_, _, _| (),
            move |_, _, window, _| Self::register_swipe_handlers(window, bar),
        ).absolute().size_full();

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(BAR_HEIGHT))
            .pl(px(10.))
            .pr(px(4.))
            .bg(crate::config::theme_color())
            .font_family("Fira Sans")
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(crate::config::text_color())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    let x = event.position.x.as_f32();
                    let y = event.position.y.as_f32();
                    this.swipe_start = Some((x, y, Instant::now()));
                    this.swipe_target = None;
                }),
            )
            .child(swipe_handlers)
            .child(left_row)
            .child(center_row)
            .child(right_row)
    }
}

impl TopBar {
    fn register_swipe_handlers(window: &mut Window, bar: gpui::Entity<Self>) {
        let entity = bar.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase != gpui::DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            let _ = entity.update(cx, |this, _| {
                let x = event.position.x.as_f32();
                let y = event.position.y.as_f32();
                this.swipe_start = Some((x, y, Instant::now()));
                this.swipe_target = None;
            });
        });

        let entity = bar.clone();
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, event_window, cx| {
            if phase != gpui::DispatchPhase::Bubble {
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

        let entity = bar.clone();
        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
            if phase != gpui::DispatchPhase::Bubble || event.button != MouseButton::Left {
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

struct TrayMenuPopup {
    menu: TrayMenu,
    tray_service: Arc<TrayService>,
    hovered_id: Option<i32>,
    was_hovered: bool,
    popup: PopupLifecycle,
    menu_height: f32,
}

impl TrayMenuPopup {
    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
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
            .bg(crate::config::theme_color())
            .text_sm()
            .text_color(crate::config::text_color());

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
                    crate::config::text_color()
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

        let animated = self.popup.wrap_panel("tray-menu", self.menu_height, body);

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

fn niri_cmd() -> Command {
    crate::language::niri_cmd()
}

fn parse_niri_workspaces(arr: &[serde_json::Value]) -> Vec<WorkspaceInfo> {
    let mut workspaces: Vec<WorkspaceInfo> = arr
        .iter()
        .filter_map(|w| {
            Some(WorkspaceInfo {
                id: w.get("id").and_then(|v| v.as_u64()).unwrap_or(0),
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

fn layout_name_to_flag(name: &str) -> String {
    crate::language::layout_name_to_flag(name)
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

fn read_cpu_times() -> Option<(u64, u64)> {
    use std::io::{BufRead, BufReader};
    let file = fs::File::open("/proc/stat").ok()?;
    let mut line = String::with_capacity(128);
    BufReader::new(file).read_line(&mut line).ok()?;
    let mut total = 0u64;
    let mut idle = 0u64;
    let mut count = 0usize;
    for tok in line.split_whitespace().skip(1) {
        if let Ok(n) = tok.parse::<u64>() {
            if count == 3 {
                idle = n;
            }
            total = total.saturating_add(n);
            count += 1;
        }
    }
    if count < 4 {
        return None;
    }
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
    use std::io::{BufRead, BufReader};
    let Ok(file) = fs::File::open("/proc/meminfo") else {
        return 0;
    };
    let mut reader = BufReader::new(file);
    let mut line = String::with_capacity(64);
    let mut total = 0u64;
    let mut avail = 0u64;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
        if total > 0 && avail > 0 {
            break;
        }
    }
    if total == 0 {
        0
    } else {
        (((total - avail) as f64 / total as f64) * 100.0).round() as u32
    }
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
            low_power_frame_interval: None,
            thermal_frame_interval: None,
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
            low_power_frame_interval: None,
            thermal_frame_interval: None,
            ..Default::default()
        }
    };

    (options, bar_width)
}

#[cfg(test)]
mod tests {
    use super::PopupKind;
    use std::collections::HashSet;

    #[test]
    fn popup_kind_ids_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for kind in PopupKind::ALL {
            assert!(seen.insert(kind.id()), "duplicate PopupKind id: {}", kind.id());
            assert_eq!(PopupKind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(PopupKind::from_id("nonexistent"), None);
    }


}
