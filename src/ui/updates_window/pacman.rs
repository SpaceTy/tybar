use std::io::{BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

pub const UPDATES_WIDGET_WIDTH: f32 = 340.0;
pub const UPDATES_WIDGET_MAX_HEIGHT: f32 = 520.0;
pub(super) const PADDING_X: f32 = 16.0;
pub(super) const PADDING_TOP: f32 = 12.0;
pub(super) const PADDING_BOTTOM: f32 = 14.0;
pub(super) const HEADER_ROW_HEIGHT: f32 = 34.0;
pub(super) const GAP: f32 = 10.0;
pub(super) const STATUS_CARD_HEIGHT: f32 = 58.0;
pub(super) const ACTION_ROW_HEIGHT: f32 = 34.0;
pub(super) const DIVIDER_HEIGHT: f32 = 1.0;
pub(super) const EMPTY_HEIGHT: f32 = 44.0;
pub(super) const ROW_HEIGHT: f32 = 36.0;
pub(super) const MAX_VISIBLE_ROWS: usize = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageUpdate {
    pub name: String,
    pub current: String,
    pub next: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    Updating { progress: f32, step: String },
    AwaitingConfirm { progress: f32, prompt: String },
    Finished { ok: bool, message: String },
}

#[derive(Debug, Clone, Default)]
pub struct UpdatesState {
    pub updates: Vec<PackageUpdate>,
    pub phase: UpdatePhase,
    pub fetched: bool,
    pub version: u64,
    pub(super) prompt_tx: Option<Sender<String>>,
}

impl Default for UpdatePhase {
    fn default() -> Self {
        Self::Idle
    }
}

impl UpdatesState {
    pub fn needs_attention(&self) -> bool {
        matches!(self.phase, UpdatePhase::AwaitingConfirm { .. })
    }

    pub fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }
}

pub fn fetch_pending_updates() -> Vec<PackageUpdate> {
    let Some(output) = Command::new("checkupdates").output().ok() else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().split_whitespace();
            let name = parts.next()?.to_string();
            let current = parts.next()?.to_string();
            let arrow = parts.next()?;
            let next = parts.next()?.to_string();
            (arrow == "->").then_some(PackageUpdate { name, current, next })
        })
        .collect()
}

pub fn updates_widget_height(item_count: usize) -> f32 {
    let list_height = if item_count == 0 {
        EMPTY_HEIGHT
    } else {
        item_count.min(MAX_VISIBLE_ROWS) as f32 * ROW_HEIGHT
    };
    let total = PADDING_TOP
        + HEADER_ROW_HEIGHT
        + GAP
        + STATUS_CARD_HEIGHT
        + GAP
        + DIVIDER_HEIGHT
        + GAP
        + list_height
        + PADDING_BOTTOM;
    total.min(UPDATES_WIDGET_MAX_HEIGHT).round()
}

pub(super) fn spawn_cli_updater() {
    let _ = Command::new("kitty")
        .args(["-e", "sudo", "pacman", "-Syu"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn is_confirm_prompt(text: &str) -> bool {
    let lower = text.trim_end().to_ascii_lowercase();
    lower.ends_with("[y/n]") || lower.ends_with("[y/n]?")
}

fn parse_pacman_progress(line: &str) -> Option<f32> {
    let open = line.find('(')?;
    let close = line[open..].find(')')? + open;
    let (done_s, total_s) = line[open + 1..close].split_once('/')?;
    let done: f32 = done_s.trim().parse().ok()?;
    let total: f32 = total_s.trim().parse().ok()?;
    (total > 0.0).then(|| (done / total).clamp(0.0, 1.0))
}

fn finish_error(shared: &Arc<Mutex<UpdatesState>>, message: String) {
    let mut guard = shared.lock().unwrap();
    guard.prompt_tx = None;
    guard.phase = UpdatePhase::Finished { ok: false, message };
    guard.bump();
}

pub(super) fn run_pacman_upgrade(
    shared: Arc<Mutex<UpdatesState>>,
    password: String,
    prompt_rx: Receiver<String>,
) {
    let mut auth_child = match Command::new("sudo")
        .args(["-S", "-p", "", "-v"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => return finish_error(&shared, format!("sudo failed ({err}); use Open CLI")),
    };
    if let Some(mut s) = auth_child.stdin.take() {
        let _ = writeln!(s, "{password}");
        let _ = s.flush();
    }
    drop(password);

    match auth_child.wait() {
        Ok(status) if status.success() => {}
        Ok(_) => return finish_error(&shared, "sudo authentication failed".to_string()),
        Err(err) => return finish_error(&shared, format!("sudo failed ({err}); use Open CLI")),
    }

    let mut child = match Command::new("sudo")
        .args(["-n", "stdbuf", "-o0", "pacman", "-Syu"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => return finish_error(&shared, format!("sudo failed ({err}); use Open CLI")),
    };

    if let Some(mut s) = child.stdin.take() {
        std::thread::spawn(move || {
            while let Ok(reply) = prompt_rx.recv() {
                if s.write_all(reply.as_bytes()).is_err() {
                    break;
                }
                let _ = s.flush();
            }
        });
    }

    let last_progress = Arc::new(Mutex::new(0.08_f32));
    let stderr_first_line = Arc::new(Mutex::new(None::<String>));

    let stderr_handle = child.stderr.take().map(|stderr| {
        let shared = shared.clone();
        let last_progress = last_progress.clone();
        let stderr_first_line = stderr_first_line.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buf = [0u8; 512];
            let mut current_line = String::new();
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for ch in String::from_utf8_lossy(&buf[..n]).chars() {
                    if ch == '\n' || ch == '\r' {
                        let trimmed = current_line.trim();
                        if !trimmed.is_empty() {
                            let mut first = stderr_first_line.lock().unwrap();
                            if first.is_none() {
                                *first = Some(trimmed.to_string());
                            }
                        }
                        current_line.clear();
                    } else {
                        current_line.push(ch);
                    }
                }
                if is_confirm_prompt(&current_line) {
                    let prompt = current_line.trim().to_string();
                    let progress = *last_progress.lock().unwrap();
                    let mut guard = shared.lock().unwrap();
                    guard.phase = UpdatePhase::AwaitingConfirm { progress, prompt };
                    guard.bump();
                    current_line.clear();
                }
            }
            let trimmed = current_line.trim();
            if !trimmed.is_empty() {
                let mut first = stderr_first_line.lock().unwrap();
                if first.is_none() {
                    *first = Some(trimmed.to_string());
                }
            }
        })
    });

    if let Some(stdout) = child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let mut buf = [0u8; 512];
        let mut current_line = String::new();
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            for ch in String::from_utf8_lossy(&buf[..n]).chars() {
                if ch == '\n' || ch == '\r' {
                    let trimmed = current_line.trim();
                    if !trimmed.is_empty() {
                        let progress = {
                            let mut lp = last_progress.lock().unwrap();
                            if let Some(p) = parse_pacman_progress(trimmed) {
                                *lp = p.max(*lp);
                            }
                            *lp
                        };
                        let mut guard = shared.lock().unwrap();
                        guard.phase = UpdatePhase::Updating {
                            progress,
                            step: trimmed.to_string(),
                        };
                        guard.bump();
                    }
                    current_line.clear();
                } else {
                    current_line.push(ch);
                }
            }
            if is_confirm_prompt(&current_line) {
                let prompt = current_line.trim().to_string();
                let progress = *last_progress.lock().unwrap();
                let mut guard = shared.lock().unwrap();
                guard.phase = UpdatePhase::AwaitingConfirm { progress, prompt };
                guard.bump();
                current_line.clear();
            }
        }
    }

    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }
    let stderr_msg = stderr_first_line.lock().unwrap().take();
    let mut guard = shared.lock().unwrap();
    guard.prompt_tx = None;
    match child.wait() {
        Ok(status) if status.success() => {
            guard.phase = UpdatePhase::Finished {
                ok: true,
                message: "System is up to date".to_string(),
            };
            guard.updates.clear();
            guard.fetched = true;
            guard.bump();
        }
        Ok(status) => {
            guard.phase = UpdatePhase::Finished {
                ok: false,
                message: stderr_msg
                    .unwrap_or_else(|| format!("Update exited with status {status}")),
            };
            guard.bump();
        }
        Err(err) => {
            guard.phase = UpdatePhase::Finished {
                ok: false,
                message: format!("Update failed: {err}"),
            };
            guard.bump();
        }
    }
}
