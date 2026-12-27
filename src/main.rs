mod assets;
mod audio;
mod battery;
mod bluetooth;
mod brightness;
mod clipboard;
mod config;
mod language;
mod launcher;
mod portal;
mod recorder;
mod sysmon;
mod topbar;
mod tray;
mod ui;
mod wifi;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{layer_shell::Layer, px, App, AppContext, WindowOptions};
use gpui_platform::application;

use crate::assets::Assets;
use crate::bluetooth::BluetoothService;
use crate::config::Config;
use crate::tray::TrayService;
use crate::ui::popup::{
    build_popup_window_options, PopupCorners, PopupHorizontal, PopupWindowSpec,
};

const MIN_EDGE_MARGIN: f32 = 24.0;
const RIGHT_MARGIN_RATIO: f32 = 0.10;

fn parse_right_margin_arg() -> Option<f32> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(value) = arg.strip_prefix("--right-margin=") {
            return value.parse::<f32>().ok().map(|v| v.max(0.0));
        }
        if arg == "--right-margin" {
            return args
                .next()
                .and_then(|value| value.parse::<f32>().ok())
                .map(|v| v.max(0.0));
        }
    }
    None
}

fn default_right_margin(cx: &App, right_margin_override: Option<f32>) -> f32 {
    if let Some(right_margin) = right_margin_override {
        return right_margin;
    }

    let display = cx
        .primary_display()
        .or_else(|| cx.displays().into_iter().next());

    display
        .map(|display| {
            let bounds = display.bounds();
            (bounds.size.width.as_f32() * RIGHT_MARGIN_RATIO)
                .round()
                .max(MIN_EDGE_MARGIN)
        })
        .unwrap_or(96.0)
}

pub fn bluetooth_widget_height(device_count: usize, max_height: f32) -> f32 {
    use crate::ui::device_row::DEVICE_ROW_HEIGHT;
    use crate::ui::window::{
        BLUETOOTH_DIVIDER_HEIGHT, BLUETOOTH_EMPTY_HEIGHT, BLUETOOTH_GAP,
        BLUETOOTH_HEADER_ROW_HEIGHT, BLUETOOTH_PADDING,
    };

    let base_height = BLUETOOTH_PADDING * 2.0
        + BLUETOOTH_HEADER_ROW_HEIGHT
        + BLUETOOTH_GAP
        + BLUETOOTH_DIVIDER_HEIGHT
        + BLUETOOTH_GAP;
    let content = if device_count == 0 {
        BLUETOOTH_EMPTY_HEIGHT
    } else {
        device_count as f32 * DEVICE_ROW_HEIGHT
    };
    (base_height + content).min(max_height).round()
}

pub fn measure_text_width_with_system(
    text: &str,
    font_size: f32,
    font_weight: gpui::FontWeight,
    text_system: &gpui::WindowTextSystem,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let font = gpui::Font {
        weight: font_weight,
        ..Default::default()
    };
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let run = gpui::TextRun {
                len: line.len(),
                font: font.clone(),
                color: gpui::black().into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped =
                text_system.shape_line(line.to_string().into(), px(font_size), &[run], None);
            f32::from(shaped.width)
        })
        .fold(0.0, f32::max)
}

pub fn measure_text_width(
    text: &str,
    font_size: f32,
    font_weight: gpui::FontWeight,
    window: &gpui::Window,
) -> f32 {
    measure_text_width_with_system(text, font_size, font_weight, window.text_system())
}

pub fn bluetooth_widget_width(
    devices: &[crate::bluetooth::BluetoothDevice],
    window: &gpui::Window,
) -> f32 {
    const MIN_WIDTH: f32 = 160.0;
    const MAX_WIDTH: f32 = 420.0;
    // outer padding (16) + row padding (16) + icon (16) + gaps (16) + switch (38) + slack (2)
    const SWITCH_ROW_CHROME: f32 = 104.0;
    const PAIR_ROW_CHROME: f32 = 110.0;

    let max_row = devices
        .iter()
        .map(|d| {
            let name_w = measure_text_width(&d.name, 14.0, gpui::FontWeight::BOLD, window);
            let addr_w = measure_text_width(
                &d.address.to_string(),
                12.0,
                gpui::FontWeight::NORMAL,
                window,
            );
            let chrome = if d.paired {
                SWITCH_ROW_CHROME
            } else {
                PAIR_ROW_CHROME
            };
            chrome + name_w.max(addr_w)
        })
        .fold(MIN_WIDTH, f32::max);

    max_row.clamp(MIN_WIDTH, MAX_WIDTH).ceil()
}

pub fn build_bluetooth_window_options(
    config: &Config,
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
    device_count: usize,
    content_width: f32,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "bluetooth-widget",
            app_id: "com.bluewidget",
            content_width,
            height: bluetooth_widget_height(device_count, config.window_height as f32),
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: true,
        },
    )
}

pub fn launcher_max_height(cx: &App) -> f32 {
    cx.primary_display()
        .map(|d| (d.bounds().size.height.as_f32() - 64.0).max(200.0))
        .unwrap_or(520.0)
}

pub fn build_launcher_window_options(
    cx: &App,
    apps: &[Arc<crate::launcher::AppEntry>],
) -> (WindowOptions, f32) {
    let text_system = gpui::WindowTextSystem::new(cx.text_system().clone());
    let content_width =
        crate::ui::launcher_window::launcher_widget_width_with_system(apps, "", 0, &text_system);
    let height = crate::ui::launcher_window::launcher_widget_height(
        apps.len(),
        launcher_max_height(cx),
    );
    let options = build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "launcher-widget",
            app_id: "com.launcherwidget",
            content_width,
            height,
            corners: PopupCorners::Both,
            horizontal: PopupHorizontal::Center,
            layer: Layer::Top,
            is_resizable: true,
        },
    );
    (options, height)
}

pub fn build_language_window_options(
    cx: &App,
    left_margin: f32,
    corners: PopupCorners,
    layout_count: usize,
) -> (WindowOptions, f32) {
    let max_height = cx
        .primary_display()
        .map(|d| (d.bounds().size.height.as_f32() - 48.0).max(160.0))
        .unwrap_or(500.0);
    let height = crate::ui::language_window::language_widget_height(layout_count, max_height);
    let options = build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "language-widget",
            app_id: "com.languagewidget",
            content_width: crate::ui::language_window::language_widget_width(layout_count),
            height,
            corners,
            horizontal: PopupHorizontal::Left {
                margin: left_margin.max(0.0),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    );
    (options, height)
}

pub fn build_battery_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "battery-widget",
            app_id: "com.batterywidget",
            content_width: crate::ui::battery_window::BATTERY_WIDGET_WIDTH,
            height: crate::ui::battery_window::BATTERY_WIDGET_HEIGHT,
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn build_theme_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "theme-widget",
            app_id: "com.themewidget",
            content_width: crate::ui::theme_window::THEME_WIDTH,
            height: crate::ui::theme_window::theme_widget_height(),
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn build_hardware_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "hardware-widget",
            app_id: "com.hardwarewidget",
            content_width: crate::ui::hardware_window::HARDWARE_WIDGET_WIDTH
                + crate::ui::hardware_window::CPU_GRAPH_EXTRA_WIDTH,
            height: crate::ui::hardware_window::HARDWARE_WIDGET_HEIGHT,
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn build_time_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "time-widget",
            app_id: "com.timewidget",
            content_width: crate::ui::time_window::TIME_WIDGET_WIDTH,
            height: crate::ui::time_window::time_widget_height(false, 0),
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn build_updates_window_options(
    cx: &App,
    item_count: usize,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "updates-widget",
            app_id: "com.updateswidget",
            content_width: crate::ui::updates_window::UPDATES_WIDGET_WIDTH,
            height: crate::ui::updates_window::updates_widget_height(item_count),
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn build_power_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
    has_kbd: bool,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "power-widget",
            app_id: "com.powerwidget",
            content_width: crate::ui::power_window::POWER_WIDGET_WIDTH,
            height: crate::ui::power_window::power_widget_height(has_kbd),
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn build_sound_window_options(
    cx: &App,
    right_margin_override: Option<f32>,
    corners: PopupCorners,
    sink_count: usize,
    source_count: usize,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "sound-widget",
            app_id: "com.soundwidget",
            content_width: crate::ui::sound_window::SOUND_WIDGET_WIDTH,
            height: crate::ui::sound_window::sound_widget_height(sink_count, source_count),
            corners,
            horizontal: PopupHorizontal::Right {
                margin: default_right_margin(cx, right_margin_override),
            },
            layer: Layer::Top,
            is_resizable: false,
        },
    )
}

pub fn wifi_widget_height(network_count: usize, max_height: f32) -> f32 {
    use crate::ui::wifi_window::{
        WIFI_DIVIDER_HEIGHT, WIFI_EMPTY_HEIGHT, WIFI_GAP, WIFI_HEADER_ROW_HEIGHT, WIFI_PADDING,
        WIFI_ROW_HEIGHT,
    };

    let base_height =
        WIFI_PADDING * 2.0 + WIFI_HEADER_ROW_HEIGHT + WIFI_GAP + WIFI_DIVIDER_HEIGHT + WIFI_GAP;
    let content = if network_count == 0 {
        WIFI_EMPTY_HEIGHT
    } else {
        network_count as f32 * WIFI_ROW_HEIGHT
    };
    (base_height + content).min(max_height).round()
}

pub fn wifi_widget_width(networks: &[crate::wifi::WifiNetwork], window: &gpui::Window) -> f32 {
    const MIN_WIDTH: f32 = 160.0;
    const MAX_WIDTH: f32 = 420.0;
    // outer padding (16) + row padding (16) + icon (16) + gaps (16) + switch (38) + slack (2)
    const ROW_CHROME: f32 = 104.0;

    let max_row = networks
        .iter()
        .map(|n| {
            let ssid_w = measure_text_width(&n.ssid, 14.0, gpui::FontWeight::BOLD, window);
            let subtitle = format!("{}% • {}", n.signal, n.security);
            let subtitle_w = measure_text_width(&subtitle, 12.0, gpui::FontWeight::NORMAL, window);
            ROW_CHROME + ssid_w.max(subtitle_w)
        })
        .fold(MIN_WIDTH, f32::max);

    max_row.clamp(MIN_WIDTH, MAX_WIDTH).ceil()
}

pub fn build_wifi_window_options(
    config: &Config,
    cx: &App,
    left_margin: f32,
    corners: PopupCorners,
    network_count: usize,
    content_width: f32,
) -> WindowOptions {
    build_popup_window_options(
        cx,
        PopupWindowSpec {
            namespace: "wifi-widget",
            app_id: "com.wifiwidget",
            content_width,
            height: wifi_widget_height(network_count, config.window_height as f32),
            corners,
            horizontal: PopupHorizontal::Left {
                margin: left_margin.max(0.0),
            },
            layer: Layer::Top,
            is_resizable: true,
        },
    )
}

pub fn ipc_socket_path() -> std::path::PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
    dir.join("tybar.sock")
}

fn send_ipc_command(cmd: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut stream = std::os::unix::net::UnixStream::connect(ipc_socket_path())?;
    writeln!(stream, "{cmd}")?;
    stream.flush()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("switch-layout") {
        let forward = match args.get(1).map(String::as_str) {
            Some("prev") | Some("previous") => false,
            _ => true,
        };
        let _ = language::switch_layout_skipping_blocked(forward);
        return;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("launcher") | Some("toggle-launcher")
    ) {
        if let Err(e) = send_ipc_command("toggle-launcher") {
            eprintln!("Failed to send launcher command to tybar: {e}");
            std::process::exit(1);
        }
        return;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("clipboard") | Some("toggle-clipboard")
    ) {
        if let Err(e) = send_ipc_command("toggle-clipboard") {
            eprintln!("Failed to send clipboard command to tybar: {e}");
            std::process::exit(1);
        }
        return;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("recording") | Some("toggle-recording") | Some("record")
    ) {
        if let Err(e) = send_ipc_command("toggle-recording") {
            eprintln!("Failed to send recording command to tybar: {e}");
            std::process::exit(1);
        }
        return;
    }

    let total_start = Instant::now();
    println!("[SPEED] tybar main() started");

    let test_anim = std::env::args().any(|a| a == "--test-anim");
    let test_hw_anim = std::env::args().any(|a| a == "--test-hw-anim");
    if test_anim || test_hw_anim {
        unsafe {
            std::env::set_var("TYBAR_TEST_ANIM", "1");
        }
    }

    let right_margin_override = parse_right_margin_arg();

    let config_start = Instant::now();
    let config = Config::load();
    crate::config::init_theme_colors(
        &config.background_color,
        &config.accent_color,
        &config.secondary_accent_color,
        &config.colors,
        config.rotate_accent_hue_speed,
    );
    crate::config::set_tray_outline_enabled(config.show_tray_outline);
    println!(
        "[SPEED] Config::load() took: {:.2?}",
        config_start.elapsed()
    );

    let bt_start = Instant::now();
    let bluetooth_service = Arc::new(Mutex::new(BluetoothService::new().unwrap_or_else(|e| {
        eprintln!("Failed to initialize Bluetooth service: {}", e);
        panic!("Bluetooth service init failed");
    })));
    println!(
        "[SPEED] BluetoothService::new() took: {:.2?}",
        bt_start.elapsed()
    );

    let tray_service = match TrayService::new() {
        Ok(service) => Some(Arc::new(service)),
        Err(e) => {
            eprintln!("Failed to initialize system tray service: {e:#}");
            None
        }
    };

    println!("[SPEED] Starting app.run()...");
    let app_run_start = Instant::now();

    application().with_assets(Assets).run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let (options, bar_width) = topbar::build_bar_options(cx);
        let open_start = Instant::now();
        let bluetooth_service_for_bar = bluetooth_service.clone();
        let tray_service_for_bar = tray_service.clone();
        let config_for_bar = config.clone();
        let open_task = cx.open_window(options, move |_, cx| {
            cx.new(|cx| {
                topbar::TopBar::new(
                    bar_width,
                    total_start,
                    bluetooth_service_for_bar,
                    tray_service_for_bar,
                    config_for_bar,
                    cx,
                )
            })
        });

        let _ = right_margin_override;

        if test_hw_anim {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(300))
                    .await;
                let handle = cx
                    .update(|cx| {
                        let options =
                            build_hardware_window_options(cx, Some(96.0), PopupCorners::Both);
                        let stats = ui::hardware_window::HardwareSnapshot {
                            cpu_pct: 42,
                            mem_pct: 58,
                            disk_pct: 37,
                            power_watts: "14W".to_string(),
                        };
                        let history = ui::hardware_window::HardwareHistory::default();
                        cx.open_window(options, move |window, cx| {
                            cx.new(move |cx| {
                                ui::hardware_window::HardwareWidget::new(
                                    window,
                                    cx,
                                    stats,
                                    history,
                                    PopupCorners::Both,
                                )
                            })
                        })
                    })
                    .await;
                if let Ok(handle) = handle {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    println!("[HW-ANIM] === START EXPAND ===");
                    let _ = handle.update(cx, |widget, window, cx| {
                        widget.toggle_cpu_graph(window, cx);
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(600))
                        .await;
                    println!("[HW-ANIM] === START COLLAPSE ===");
                    let _ = handle.update(cx, |widget, window, cx| {
                        widget.toggle_cpu_graph(window, cx);
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(600))
                        .await;
                    println!("[HW-ANIM] === START WINDOW CLOSE ===");
                    let _ = handle.update(cx, |widget, window, cx| {
                        widget.start_close(window, cx);
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        }

        if test_anim {
            let bt_for_test = bluetooth_service.clone();
            let config_for_test = config.clone();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                let handle = cx
                    .update(|cx| {
                        let options = build_bluetooth_window_options(
                            &config_for_test,
                            cx,
                            Some(96.0),
                            PopupCorners::Both,
                            3,
                            config_for_test.window_width as f32,
                        );
                        cx.open_window(options, move |window, cx| {
                            let bt = bt_for_test.clone();
                            cx.new(move |cx| {
                                ui::window::BluetoothWidget::new(
                                    window,
                                    cx,
                                    bt,
                                    false,
                                    true,
                                    Vec::new(),
                                    PopupCorners::Both,
                                )
                            })
                        })
                    })
                    .await;
                if let Ok(handle) = handle {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(700))
                        .await;
                    let _ = handle.update(cx, |widget, window, cx| {
                        widget.start_close(window, cx);
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(600))
                        .await;
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        }

        cx.spawn(async move |_| match open_task.await {
            Ok(_) => {
                println!(
                    "[SPEED] window opened in {:.2?} (t+{:.2?})",
                    open_start.elapsed(),
                    total_start.elapsed()
                );
            }
            Err(error) => {
                eprintln!("Failed to open tybar window: {error:#}");
            }
        })
        .detach();
    });

    println!("[SPEED] app.run() took: {:.2?}", app_run_start.elapsed());
    println!(
        "[SPEED] Total application runtime: {:.2?}",
        total_start.elapsed()
    );
}
