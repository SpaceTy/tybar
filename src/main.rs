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
mod test_anim;
mod topbar;
mod tray;
mod ui;
mod wifi;
mod window_options;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::AppContext;
use gpui_platform::application;

use crate::assets::Assets;
use crate::bluetooth::BluetoothService;
use crate::config::Config;
use crate::tray::TrayService;

pub use crate::ui::popup::{measure_text_width, measure_text_width_with_system};
pub use crate::window_options::*;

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

fn handle_cli_subcommand(args: &[String]) -> bool {
    match args.first().map(String::as_str) {
        Some("choose-screen") => {
            if let Err(error) = portal::choose_screen() {
                eprintln!("Screen selection failed: {error}");
                std::process::exit(1);
            }
            true
        }
        Some("switch-layout") => {
            let forward = !matches!(args.get(1).map(String::as_str), Some("prev" | "previous"));
            let _ = language::switch_layout_skipping_blocked(forward);
            true
        }
        Some("launcher" | "toggle-launcher") => {
            if let Err(e) = send_ipc_command("toggle-launcher") {
                eprintln!("Failed to send launcher command to tybar: {e}");
                std::process::exit(1);
            }
            true
        }
        Some("clipboard" | "toggle-clipboard") => {
            if let Err(e) = send_ipc_command("toggle-clipboard") {
                eprintln!("Failed to send clipboard command to tybar: {e}");
                std::process::exit(1);
            }
            true
        }
        Some("recording" | "toggle-recording" | "record") => {
            if let Err(e) = send_ipc_command("toggle-recording") {
                eprintln!("Failed to send recording command to tybar: {e}");
                std::process::exit(1);
            }
            true
        }
        _ => false,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if handle_cli_subcommand(&args) {
        return;
    }

    let total_start = Instant::now();
    println!("[SPEED] tybar main() started");

    let test_anim = args.iter().any(|a| a == "--test-anim");
    let test_hw_anim = args.iter().any(|a| a == "--test-hw-anim");
    if test_anim || test_hw_anim {
        unsafe {
            std::env::set_var("TYBAR_TEST_ANIM", "1");
        }
    }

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
        eprintln!("Failed to initialize Bluetooth service: {e}");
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

        if test_hw_anim {
            test_anim::spawn_hw_anim_test(cx);
        }
        if test_anim {
            test_anim::spawn_bt_anim_test(cx, bluetooth_service.clone(), config.clone());
        }

        cx.spawn(async move |_| match open_task.await {
            Ok(_) => println!(
                "[SPEED] window opened in {:.2?} (t+{:.2?})",
                open_start.elapsed(),
                total_start.elapsed()
            ),
            Err(error) => eprintln!("Failed to open tybar window: {error:#}"),
        })
        .detach();
    });

    println!("[SPEED] app.run() took: {:.2?}", app_run_start.elapsed());
    println!(
        "[SPEED] Total application runtime: {:.2?}",
        total_start.elapsed()
    );
}
