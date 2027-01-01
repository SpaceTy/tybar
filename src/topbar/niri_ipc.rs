use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::process::Stdio;

use futures::StreamExt;
use gpui::Context;

use super::system::{niri_cmd, parse_niri_workspaces};
use super::{TopBar, WorkspaceInfo};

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

fn handle_niri_line(
    line: &str,
    names: &mut Vec<String>,
    workspaces: &mut Vec<WorkspaceInfo>,
    tx: &futures::channel::mpsc::UnboundedSender<NiriEvent>,
) -> bool {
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
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let idx = kl.get("current_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let flag = names
            .get(idx)
            .map(|n| crate::language::layout_name_to_flag(n))
            .unwrap_or_else(|| "??".to_string());
        return tx
            .unbounded_send(NiriEvent::Layouts {
                names: names.clone(),
                idx,
                flag,
            })
            .is_ok();
    }
    if let Some(idx) = val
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
                    flag: crate::language::layout_name_to_flag(name),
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
            if ev.get("focused").and_then(|v| v.as_bool()).unwrap_or(true) {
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
                        .unbounded_send(NiriEvent::Workspaces(workspaces.clone()))
                        .is_ok();
                }
            }
        }
    } else if let Some(ev) = val.get("WorkspaceUrgencyChanged") {
        if let Some(ws_id) = ev.get("id").and_then(|v| v.as_u64()) {
            let urgent = ev.get("urgent").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(w) = workspaces.iter_mut().find(|w| w.id == ws_id) {
                if w.is_urgent != urgent {
                    w.is_urgent = urgent;
                    return tx
                        .unbounded_send(NiriEvent::Workspaces(workspaces.clone()))
                        .is_ok();
                }
            }
        }
    }
    true
}

pub(super) fn spawn_niri_monitor(cx: &mut Context<TopBar>) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<NiriEvent>();
    let _ = std::thread::Builder::new()
        .name("tybar-niri".to_string())
        .spawn(move || {
            let mut names = Vec::new();
            let mut workspaces = Vec::new();
            if let Some(mut stream) = crate::language::connect_niri_socket() {
                if stream.write_all(b"\"EventStream\"\n").is_ok() && stream.flush().is_ok() {
                    for line in BufReader::new(stream).lines().map_while(Result::ok) {
                        if !handle_niri_line(&line, &mut names, &mut workspaces, &tx) {
                            break;
                        }
                    }
                    return;
                }
            }
            let Ok(mut child) = niri_cmd()
                .args(["msg", "--json", "event-stream"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            if let Some(stdout) = child.stdout.take() {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if !handle_niri_line(&line, &mut names, &mut workspaces, &tx) {
                        break;
                    }
                }
            }
            let _ = child.kill();
        });

    cx.spawn(async move |this, cx| {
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
                            if handle.update(cx, |w, _, cx| w.set_current_idx(idx, cx)).is_err() {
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
                            if handle.update(cx, |w, _, cx| w.set_current_idx(idx, cx)).is_err() {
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

pub(super) fn spawn_ipc_listener(cx: &mut Context<TopBar>) {
    let (ipc_tx, mut ipc_rx) = futures::channel::mpsc::unbounded::<String>();
    let _ = std::thread::Builder::new()
        .name("tybar-ipc".to_string())
        .spawn(move || {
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
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let cmd = line.trim();
                    if !cmd.is_empty() && ipc_tx.unbounded_send(cmd.to_string()).is_err() {
                        return;
                    }
                }
            }
        });

    cx.spawn(async move |this, cx| {
        while let Some(cmd) = ipc_rx.next().await {
            let ok = this
                .update(cx, |this, cx| match cmd.as_str() {
                    "toggle-launcher" | "launcher" => this.toggle_launcher_widget(cx),
                    "toggle-clipboard" | "clipboard" => this.toggle_clipboard_widget_at(None, cx),
                    "toggle-recording" | "recording" | "record" => {
                        this.toggle_recording_widget_at(None, cx)
                    }
                    _ => {}
                })
                .is_ok();
            if !ok {
                break;
            }
        }
    })
    .detach();
}
