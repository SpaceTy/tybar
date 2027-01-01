use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    point, px, App, Bounds, Size, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions,
};

use super::{ElementPosition, WorkspaceInfo, BAR_HEIGHT};

pub(super) fn bluetooth_status_label(
    powered: bool,
    devices: &[crate::bluetooth::BluetoothDevice],
) -> String {
    if !powered {
        return "off".to_string();
    }
    devices
        .iter()
        .find(|device| device.connected && !device.name.is_empty())
        .map(|device| device.name.clone())
        .unwrap_or_else(|| "on".to_string())
}

fn positions_file_path() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(base).join("topbar-positions.json")
}

pub(super) fn write_positions_file(positions: &HashMap<String, ElementPosition>) {
    if let Ok(json) = serde_json::to_string_pretty(positions) {
        let _ = fs::write(positions_file_path(), json);
    }
}

pub(super) fn spawn_detached(cmd: &str, args: &[&str]) {
    let _ = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub(super) fn spawn_shell(script: &str) {
    spawn_detached("sh", &["-c", script]);
}

pub(super) fn niri_cmd() -> Command {
    crate::language::niri_cmd()
}

pub(super) fn parse_niri_workspaces(arr: &[serde_json::Value]) -> Vec<WorkspaceInfo> {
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

pub(super) fn read_volume() -> (u32, bool) {
    let Some(output) = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()
    else {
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

pub(super) fn read_cpu_times() -> Option<(u64, u64)> {
    let file = fs::File::open("/proc/stat").ok()?;
    let mut line = String::with_capacity(128);
    BufReader::new(file).read_line(&mut line).ok()?;
    let (mut total, mut idle, mut count) = (0u64, 0u64, 0usize);
    for tok in line.split_whitespace().skip(1) {
        if let Ok(n) = tok.parse::<u64>() {
            if count == 3 {
                idle = n;
            }
            total = total.saturating_add(n);
            count += 1;
        }
    }
    (count >= 4).then_some((idle, total))
}

pub(super) fn read_cpu_usage(prev: &mut Option<(u64, u64)>) -> u32 {
    let Some(curr) = read_cpu_times() else { return 0 };
    let pct = prev
        .map(|p| {
            let total_diff = curr.1.saturating_sub(p.1);
            let idle_diff = curr.0.saturating_sub(p.0);
            if total_diff > 0 {
                (((total_diff - idle_diff) as f64 / total_diff as f64) * 100.0).round() as u32
            } else {
                0
            }
        })
        .unwrap_or(0);
    *prev = Some(curr);
    pct
}

pub(super) fn read_mem_usage() -> u32 {
    let Ok(file) = fs::File::open("/proc/meminfo") else {
        return 0;
    };
    let mut reader = BufReader::new(file);
    let mut line = String::with_capacity(64);
    let (mut total, mut avail) = (0u64, 0u64);
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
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
