use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

use directories::ProjectDirs;

#[derive(Debug, Clone)]
pub struct KeyboardLayoutState {
    pub names: Vec<String>,
    pub current_idx: usize,
}

fn discover_niri_socket() -> Option<PathBuf> {
    if let Some(sock) = std::env::var_os("NIRI_SOCKET") {
        let p = PathBuf::from(sock);
        if p.exists() {
            return Some(p);
        }
    }
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let entries = fs::read_dir(&runtime_dir).ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("niri.") && name.ends_with(".sock") {
            let path = entry.path();
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
                best = Some((mtime, path));
            }
        }
    }
    best.map(|(_, sock)| sock)
}

pub fn connect_niri_socket() -> Option<UnixStream> {
    static CACHED_SOCK: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    let cache = CACHED_SOCK.get_or_init(|| Mutex::new(None));

    if let Ok(guard) = cache.lock() {
        if let Some(path) = guard.as_ref() {
            if let Ok(stream) = UnixStream::connect(path) {
                return Some(stream);
            }
        }
    }

    let path = discover_niri_socket()?;
    let stream = UnixStream::connect(&path).ok()?;
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(path);
    }
    Some(stream)
}

pub fn niri_ipc_request(request_json: &str) -> Option<String> {
    let mut stream = connect_niri_socket()?;
    stream.write_all(request_json.as_bytes()).ok()?;
    stream.write_all(b"\n").ok()?;
    stream.flush().ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    Some(line)
}

pub fn niri_send_action(action_json: &str) -> bool {
    let payload = format!("{{\"Action\":{action_json}}}");
    niri_ipc_request(&payload)
        .map(|resp| resp.contains("\"Ok\""))
        .unwrap_or(false)
}

pub fn niri_cmd() -> Command {
    let mut cmd = Command::new("niri");
    if std::env::var_os("NIRI_SOCKET").is_none() {
        if let Some(sock) = discover_niri_socket() {
            cmd.env("NIRI_SOCKET", sock);
        }
    }
    cmd
}

pub fn blocked_languages_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "tybar")
        .map(|proj_dirs| proj_dirs.config_dir().join("blocked_languages.txt"))
}

pub fn load_blocked_languages() -> HashSet<String> {
    let Some(path) = blocked_languages_path() else {
        return HashSet::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

pub fn save_blocked_languages(blocked: &HashSet<String>) {
    let Some(path) = blocked_languages_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut names: Vec<&str> = blocked.iter().map(String::as_str).collect();
    names.sort_unstable();
    let content = if names.is_empty() {
        String::new()
    } else {
        format!("{}\n", names.join("\n"))
    };
    let _ = fs::write(path, content);
}

pub fn layout_name_to_flag(name: &str) -> String {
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

pub fn read_keyboard_layouts() -> Option<KeyboardLayoutState> {
    let val = if let Some(resp) = niri_ipc_request("\"KeyboardLayouts\"") {
        serde_json::from_str::<serde_json::Value>(&resp)
            .ok()
            .and_then(|v| v.get("Ok")?.get("KeyboardLayouts").cloned())
    } else {
        None
    }
    .or_else(|| {
        let output = niri_cmd()
            .args(["msg", "-j", "keyboard-layouts"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        serde_json::from_slice::<serde_json::Value>(&output.stdout).ok()
    })?;

    let current_idx = val.get("current_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let names = val
        .get("names")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if names.is_empty() {
        return None;
    }
    let max_idx = names.len().saturating_sub(1);
    Some(KeyboardLayoutState {
        names,
        current_idx: current_idx.min(max_idx),
    })
}

pub fn switch_to_layout_index(idx: usize) {
    let action = format!("{{\"SwitchLayout\":{{\"layout\":{{\"Index\":{idx}}}}}}}");
    if !niri_send_action(&action) {
        let _ = niri_cmd()
            .args(["msg", "action", "switch-layout", &idx.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

pub fn find_next_unblocked(
    state: &KeyboardLayoutState,
    blocked: &HashSet<String>,
    forward: bool,
) -> Option<usize> {
    let len = state.names.len();
    if len == 0 {
        return None;
    }
    for step in 1..=len {
        let candidate = if forward {
            (state.current_idx + step) % len
        } else {
            (state.current_idx + len - (step % len)) % len
        };
        if !blocked.contains(&state.names[candidate]) {
            return Some(candidate);
        }
    }
    None
}

/// Switches niri to the next (or previous) unblocked keyboard layout.
/// Returns `true` if a layout switch command was dispatched.
pub fn switch_layout_skipping_blocked(forward: bool) -> bool {
    let Some(state) = read_keyboard_layouts() else {
        return false;
    };
    let blocked = load_blocked_languages();
    let Some(target) = find_next_unblocked(&state, &blocked, forward) else {
        return false;
    };
    if target == state.current_idx {
        return false;
    }
    let action = format!("{{\"SwitchLayout\":{{\"layout\":{{\"Index\":{target}}}}}}}");
    if niri_send_action(&action) {
        return true;
    }
    let status = niri_cmd()
        .args(["msg", "action", "switch-layout", &target.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    status.map(|s| s.success()).unwrap_or(false)
}
