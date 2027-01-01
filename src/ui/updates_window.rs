use std::io::{BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, px, rgb, rgba, svg, AnimationExt, Context, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, Render, Subscription, Window,
};

use crate::ui::popup::{header_icon_button, PopupCorners, PopupLifecycle};

pub const UPDATES_WIDGET_WIDTH: f32 = 340.0;
pub const UPDATES_WIDGET_MAX_HEIGHT: f32 = 520.0;

const PADDING_X: f32 = 16.0;
const PADDING_TOP: f32 = 12.0;
const PADDING_BOTTOM: f32 = 14.0;
const HEADER_ROW_HEIGHT: f32 = 34.0;
const GAP: f32 = 10.0;
const STATUS_CARD_HEIGHT: f32 = 58.0;
const ACTION_ROW_HEIGHT: f32 = 34.0;
const DIVIDER_HEIGHT: f32 = 1.0;
const EMPTY_HEIGHT: f32 = 44.0;
const ROW_HEIGHT: f32 = 36.0;
const MAX_VISIBLE_ROWS: usize = 7;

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
    Updating {
        progress: f32,
        step: String,
    },
    AwaitingConfirm {
        progress: f32,
        prompt: String,
    },
    Finished {
        ok: bool,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct UpdatesState {
    pub updates: Vec<PackageUpdate>,
    pub phase: UpdatePhase,
    pub fetched: bool,
    pub version: u64,
    prompt_tx: Option<Sender<String>>,
}

impl Default for UpdatesState {
    fn default() -> Self {
        Self {
            updates: Vec::new(),
            phase: UpdatePhase::Idle,
            fetched: false,
            version: 0,
            prompt_tx: None,
        }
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

fn is_confirm_prompt(text: &str) -> bool {
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with("[y/n]") || lower.ends_with("[y/n]?")
}

pub fn fetch_pending_updates() -> Vec<PackageUpdate> {
    let output = Command::new("checkupdates").output().ok();
    let Some(output) = output else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            // Format: "<pkg> <old> -> <new>"
            let mut parts = line.split_whitespace();
            let name = parts.next()?.to_string();
            let current = parts.next()?.to_string();
            let arrow = parts.next()?;
            let next = parts.next()?.to_string();
            if arrow != "->" {
                return None;
            }
            Some(PackageUpdate {
                name,
                current,
                next,
            })
        })
        .collect()
}

pub fn updates_widget_height(item_count: usize) -> f32 {
    updates_widget_height_with_action(item_count, false)
}

fn updates_widget_height_with_action(item_count: usize, show_action_row: bool) -> f32 {
    let list_height = if item_count == 0 {
        EMPTY_HEIGHT
    } else {
        item_count.min(MAX_VISIBLE_ROWS) as f32 * ROW_HEIGHT
    };
    let action_height = if show_action_row {
        ACTION_ROW_HEIGHT + GAP
    } else {
        0.0
    };
    let total = PADDING_TOP
        + HEADER_ROW_HEIGHT
        + GAP
        + STATUS_CARD_HEIGHT
        + GAP
        + action_height
        + DIVIDER_HEIGHT
        + GAP
        + list_height
        + PADDING_BOTTOM;
    total.min(UPDATES_WIDGET_MAX_HEIGHT).round()
}

fn spawn_cli_updater() {
    let _ = Command::new("kitty")
        .args(["-e", "sudo", "pacman", "-Syu"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn parse_pacman_progress(line: &str) -> Option<f32> {
    // Matches "(1/12) upgrading foo..." or "(3/10) downloading ..."
    let open = line.find('(')?;
    let close = line[open..].find(')')? + open;
    let inner = &line[open + 1..close];
    let (done_s, total_s) = inner.split_once('/')?;
    let done: f32 = done_s.trim().parse().ok()?;
    let total: f32 = total_s.trim().parse().ok()?;
    if total > 0.0 {
        Some((done / total).clamp(0.0, 1.0))
    } else {
        None
    }
}

pub struct UpdatesWidget {
    shared_state: Arc<Mutex<UpdatesState>>,
    updates: Vec<PackageUpdate>,
    phase: UpdatePhase,
    window_height: f32,
    prompting_password: bool,
    password_input: String,
    hovered_index: Option<usize>,
    focus_handle: FocusHandle,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl UpdatesWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        shared_state: Arc<Mutex<UpdatesState>>,
        corners: PopupCorners,
    ) -> Self {
        let (initial_updates, initial_phase, already_fetched, initial_version) = {
            let guard = shared_state.lock().unwrap();
            (
                guard.updates.clone(),
                guard.phase.clone(),
                guard.fetched,
                guard.version,
            )
        };
        let window_height = updates_widget_height(initial_updates.len());
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            shared_state: shared_state.clone(),
            updates: initial_updates,
            phase: initial_phase.clone(),
            window_height,
            prompting_password: false,
            password_input: String::new(),
            hovered_index: None,
            focus_handle,
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };

        // Sync UI with shared background state using version checks (zero cloning when unchanged,
        // fast 120ms cadence only during active checks/upgrades, relaxed 1s cadence while idle).
        cx.spawn(async move |this, cx| {
            let mut last_seen_version = initial_version;
            loop {
                let active = {
                    let guard = shared_state.lock().unwrap();
                    matches!(
                        guard.phase,
                        UpdatePhase::Checking
                            | UpdatePhase::Updating { .. }
                            | UpdatePhase::AwaitingConfirm { .. }
                    )
                };
                let interval = if active {
                    Duration::from_millis(120)
                } else {
                    Duration::from_secs(1)
                };
                cx.background_executor().timer(interval).await;

                let maybe_snap = {
                    let guard = shared_state.lock().unwrap();
                    if guard.version != last_seen_version {
                        last_seen_version = guard.version;
                        Some((guard.updates.clone(), guard.phase.clone()))
                    } else {
                        None
                    }
                };
                let keep_going = this
                    .update(cx, |this, cx| {
                        if this.popup.is_closing() {
                            return false;
                        }
                        if let Some((updates, phase)) = maybe_snap {
                            if this.updates != updates || this.phase != phase {
                                this.updates = updates;
                                this.phase = phase;
                                this.window_height = updates_widget_height(this.updates.len());
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        this._subscriptions
            .push(PopupLifecycle::observe_activation(window, cx, |w| {
                &mut w.popup
            }));

        // Only kick off an initial check if we haven't fetched yet and nothing is running
        if !already_fetched && matches!(initial_phase, UpdatePhase::Idle) {
            this.refresh(cx);
        }

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.phase,
            UpdatePhase::Updating { .. } | UpdatePhase::AwaitingConfirm { .. }
        ) {
            return;
        }
        self.phase = UpdatePhase::Checking;
        {
            let mut guard = self.shared_state.lock().unwrap();
            if matches!(
                guard.phase,
                UpdatePhase::Updating { .. } | UpdatePhase::AwaitingConfirm { .. }
            ) {
                return;
            }
            guard.phase = UpdatePhase::Checking;
            guard.bump();
        }
        cx.notify();

        let shared = self.shared_state.clone();
        cx.background_executor()
            .spawn(async move {
                let list = fetch_pending_updates();
                let mut guard = shared.lock().unwrap();
                if matches!(guard.phase, UpdatePhase::Checking) {
                    guard.phase = UpdatePhase::Idle;
                }
                guard.updates = list;
                guard.fetched = true;
                guard.bump();
            })
            .detach();
    }

    fn open_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.phase,
            UpdatePhase::Updating { .. } | UpdatePhase::AwaitingConfirm { .. }
        ) {
            return;
        }
        if self.updates.is_empty() {
            self.refresh(cx);
            return;
        }
        self.prompting_password = true;
        self.password_input.clear();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn respond_to_prompt(&mut self, yes: bool, cx: &mut Context<Self>) {
        let progress = match &self.phase {
            UpdatePhase::AwaitingConfirm { progress, .. } => *progress,
            _ => return,
        };
        let next_phase = UpdatePhase::Updating {
            progress,
            step: if yes {
                "Confirmed — continuing...".to_string()
            } else {
                "Declined — continuing...".to_string()
            },
        };
        self.phase = next_phase.clone();
        {
            let mut guard = self.shared_state.lock().unwrap();
            if let Some(tx) = &guard.prompt_tx {
                let _ = tx.send(if yes { "y\n".to_string() } else { "n\n".to_string() });
            }
            guard.phase = next_phase;
            guard.bump();
        }
        cx.notify();
    }

    fn cancel_password_prompt(&mut self, cx: &mut Context<Self>) {
        self.prompting_password = false;
        self.password_input.clear();
        cx.notify();
    }

    fn submit_password(&mut self, cx: &mut Context<Self>) {
        let password = std::mem::take(&mut self.password_input);
        self.prompting_password = false;
        if password.is_empty() {
            cx.notify();
            return;
        }
        self.run_update_with_password(password, cx);
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompting_password {
            if event.keystroke.key == "escape" {
                self.start_close(window, cx);
            }
            return;
        }

        match event.keystroke.key.as_str() {
            "enter" => self.submit_password(cx),
            "escape" => self.cancel_password_prompt(cx),
            "backspace" => {
                self.password_input.pop();
                cx.notify();
            }
            _ => {
                if !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt {
                    if let Some(ch) = &event.keystroke.key_char {
                        self.password_input.push_str(ch);
                        cx.notify();
                    }
                }
            }
        }
    }

    fn run_update_with_password(&mut self, password: String, cx: &mut Context<Self>) {
        if matches!(
            self.phase,
            UpdatePhase::Updating { .. } | UpdatePhase::AwaitingConfirm { .. }
        ) {
            return;
        }

        let (prompt_tx, prompt_rx) = mpsc::channel::<String>();
        let initial_phase = UpdatePhase::Updating {
            progress: 0.05,
            step: "Authenticating with sudo...".to_string(),
        };
        self.phase = initial_phase.clone();
        {
            let mut guard = self.shared_state.lock().unwrap();
            if matches!(
                guard.phase,
                UpdatePhase::Updating { .. } | UpdatePhase::AwaitingConfirm { .. }
            ) {
                return;
            }
            guard.phase = initial_phase;
            guard.prompt_tx = Some(prompt_tx);
            guard.bump();
        }
        cx.notify();

        let shared = self.shared_state.clone();

        cx.background_executor()
            .spawn(async move {
                // Authenticate sudo separately so the password is never left in
                // stdin for pacman's [Y/n] prompts (e.g. when sudo's timestamp
                // is already cached).
                let auth_child = Command::new("sudo")
                    .args(["-S", "-p", "", "-v"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn();

                let mut auth_child = match auth_child {
                    Ok(c) => c,
                    Err(err) => {
                        let mut guard = shared.lock().unwrap();
                        guard.prompt_tx = None;
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: format!("sudo failed ({err}); use Open CLI"),
                        };
                        guard.bump();
                        return;
                    }
                };

                if let Some(mut s) = auth_child.stdin.take() {
                    let _ = writeln!(s, "{password}");
                    let _ = s.flush();
                }
                drop(password);

                match auth_child.wait() {
                    Ok(status) if status.success() => {}
                    Ok(_) => {
                        let mut guard = shared.lock().unwrap();
                        guard.prompt_tx = None;
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: "sudo authentication failed".to_string(),
                        };
                        guard.bump();
                        return;
                    }
                    Err(err) => {
                        let mut guard = shared.lock().unwrap();
                        guard.prompt_tx = None;
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: format!("sudo failed ({err}); use Open CLI"),
                        };
                        guard.bump();
                        return;
                    }
                }

                let child = Command::new("sudo")
                    .args(["-n", "stdbuf", "-o0", "pacman", "-Syu"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn();

                let mut child = match child {
                    Ok(c) => c,
                    Err(err) => {
                        let mut guard = shared.lock().unwrap();
                        guard.prompt_tx = None;
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: format!("sudo failed ({err}); use Open CLI"),
                        };
                        guard.bump();
                        return;
                    }
                };

                // Forward user Yes/No replies from the widget to pacman's stdin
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

                // Read stderr concurrently so prompts written to stderr (such as
                // pacman's [Y/n] confirmation) are shown immediately instead of
                // blocking until stdout hits EOF.
                let stderr_handle = child.stderr.take().map(|stderr| {
                    let shared = shared.clone();
                    let last_progress = last_progress.clone();
                    let stderr_first_line = stderr_first_line.clone();
                    std::thread::spawn(move || {
                        let mut reader = BufReader::new(stderr);
                        let mut buf = [0u8; 512];
                        let mut current_line = String::new();
                        loop {
                            let n = match reader.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => n,
                            };
                            let chunk = String::from_utf8_lossy(&buf[..n]);
                            for ch in chunk.chars() {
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
                    loop {
                        let n = match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        let chunk = String::from_utf8_lossy(&buf[..n]);
                        for ch in chunk.chars() {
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
                        let msg = stderr_msg
                            .unwrap_or_else(|| format!("Update exited with status {}", status));
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: msg,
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
            })
            .detach();
    }

}

impl Render for UpdatesWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.updates.len();
        let real_height = window.viewport_size().height.as_f32();
        if real_height > 0.0 {
            self.window_height = real_height;
        }

        let header = div()
            .h(px(HEADER_ROW_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("updates-icon-run")
                            .w(px(26.))
                            .h(px(26.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(crate::config::text_color_alpha(0x1a)))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_password_prompt(window, cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/download.svg")
                                    .size(px(16.))
                                    .text_color(crate::config::accent_color()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color())
                            .child("Updates"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .child(header_icon_button(
                        "updates-open-cli",
                        "icons/terminal.svg",
                        15.0,
                        cx.listener(|this, _, window, cx| {
                            spawn_cli_updater();
                            this.start_close(window, cx);
                        }),
                    ))
                    .child(header_icon_button(
                        "updates-refresh",
                        "icons/refresh.svg",
                        15.0,
                        cx.listener(|this, _, _, cx| {
                            this.refresh(cx);
                        }),
                    )),
            );

        // Progress / status report card
        let (status_title, status_sub, progress_opt, accent_color) = match &self.phase {
            UpdatePhase::Idle => {
                if count == 0 {
                    (
                        "System up to date".to_string(),
                        "No pending pacman updates".to_string(),
                        None,
                        0xa6e3a1_u32,
                    )
                } else {
                    (
                        format!(
                            "{count} update{} available",
                            if count == 1 { "" } else { "s" }
                        ),
                        "Ready to update via pacman".to_string(),
                        None,
                        crate::config::accent_rgb(),
                    )
                }
            }
            UpdatePhase::Checking => (
                "Checking for updates...".to_string(),
                "Running checkupdates".to_string(),
                Some(0.35),
                crate::config::accent_rgb(),
            ),
            UpdatePhase::Updating { progress, step } => (
                format!("Updating... {}%", (progress * 100.0).round() as u32),
                step.clone(),
                Some(*progress),
                crate::config::accent_rgb(),
            ),
            UpdatePhase::AwaitingConfirm { progress, prompt } => (
                "Confirmation required".to_string(),
                prompt.clone(),
                Some(*progress),
                0xf38ba8_u32,
            ),
            UpdatePhase::Finished { ok, message } => (
                if *ok {
                    "Update complete".to_string()
                } else {
                    "Update stopped".to_string()
                },
                message.clone(),
                if *ok { Some(1.0) } else { None },
                if *ok { 0xa6e3a1_u32 } else { 0xf38ba8_u32 },
            ),
        };

        let corner_color = crate::config::text_color_alpha(0x44);
        let corner_size = 9.0;
        let corner_radius = 5.0;
        let status_card = div()
            .relative()
            .h(px(STATUS_CARD_HEIGHT))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(corner_size))
                    .h(px(corner_size))
                    .border_t_1()
                    .border_l_1()
                    .rounded_tl(px(corner_radius))
                    .border_color(corner_color),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .w(px(corner_size))
                    .h(px(corner_size))
                    .border_t_1()
                    .border_r_1()
                    .rounded_tr(px(corner_radius))
                    .border_color(corner_color),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w(px(corner_size))
                    .h(px(corner_size))
                    .border_b_1()
                    .border_l_1()
                    .rounded_bl(px(corner_radius))
                    .border_color(corner_color),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .w(px(corner_size))
                    .h(px(corner_size))
                    .border_b_1()
                    .border_r_1()
                    .rounded_br(px(corner_radius))
                    .border_color(corner_color),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(accent_color))
                            .child(status_title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(crate::config::text_color_alpha(0xa8))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(status_sub),
                    ),
            )
            .child(
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded(px(2.))
                    .bg(crate::config::text_color_alpha(0x1a))
                    .overflow_hidden()
                    .when_some(progress_opt, |el, p| {
                        el.child(
                            div()
                                .h_full()
                                .w(gpui::relative(p.clamp(0.02, 1.0)))
                                .rounded(px(2.))
                                .bg(rgb(accent_color)),
                        )
                    }),
            );

        // Conditional action row: only shown for [Y/n] confirmation or sudo password input.
        let is_awaiting_confirm = matches!(self.phase, UpdatePhase::AwaitingConfirm { .. });
        let action_row: Option<gpui::AnyElement> = if is_awaiting_confirm {
            Some(
                div()
                    .h(px(ACTION_ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("updates-confirm-yes")
                            .flex_1()
                            .h_full()
                            .rounded(px(7.))
                            .bg(crate::config::color_alpha(crate::config::ColorKey::Success, 0xcc))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.respond_to_prompt(true, cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0x11111b))
                                    .child("Yes"),
                            ),
                    )
                    .child(
                        div()
                            .id("updates-confirm-no")
                            .flex_1()
                            .h_full()
                            .rounded(px(7.))
                            .bg(crate::config::color_alpha(crate::config::ColorKey::Danger, 0xcc))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.respond_to_prompt(false, cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0x11111b))
                                    .child("No"),
                            ),
                    )
                    .into_any_element(),
            )
        } else if self.prompting_password {
            let masked = if self.password_input.is_empty() {
                "Enter sudo password...".to_string()
            } else {
                "•".repeat(self.password_input.chars().count())
            };
            let text_color = if self.password_input.is_empty() {
                rgba(0xffffff66)
            } else {
                crate::config::text_color()
            };

            Some(
                div()
                    .h(px(ACTION_ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("updates-password-input")
                            .flex_1()
                            .h_full()
                            .px(px(10.))
                            .rounded(px(7.))
                            .bg(crate::config::text_color_alpha(0x14))
                            .border_1()
                            .border_color(crate::config::accent_color_alpha(0x88))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .cursor_text()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.focus_handle.focus(window, cx);
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(text_color)
                                    .whitespace_nowrap()
                                    .child(masked),
                            ),
                    )
                    .child(
                        div()
                            .id("updates-password-submit")
                            .px(px(12.))
                            .h_full()
                            .rounded(px(7.))
                            .bg(crate::config::accent_color_alpha(0xcc))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_password(cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0x11111b))
                                    .child("Run"),
                            ),
                    )
                    .child(
                        div()
                            .id("updates-password-cancel")
                            .w(px(ACTION_ROW_HEIGHT))
                            .h_full()
                            .rounded(px(7.))
                            .bg(crate::config::text_color_alpha(0x1a))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(crate::config::text_color_alpha(0x28)))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_password_prompt(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/close.svg")
                                    .size(px(13.))
                                    .text_color(crate::config::text_color()),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let divider = div()
            .h(px(DIVIDER_HEIGHT))
            .w_full()
            .bg(crate::config::text_color_alpha(0x1f));

        // Package list
        let list_section = if self.updates.is_empty() {
            div()
                .h(px(EMPTY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(crate::config::text_color_alpha(0x88))
                .child("No pending packages")
                .into_any_element()
        } else {
            let mut list = div()
                .id("updates-list")
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .max_h(px(MAX_VISIBLE_ROWS as f32 * ROW_HEIGHT));
            for (idx, pkg) in self.updates.iter().enumerate() {
                let is_hovered = self.hovered_index == Some(idx);
                list = list.child(
                    div()
                        .id(("update-pkg", idx))
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(6.))
                        .rounded(px(6.))
                        .bg(if is_hovered {
                            rgba(0xffffff16)
                        } else {
                            rgba(0x00000000)
                        })
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                if this.hovered_index != Some(idx) {
                                    this.hovered_index = Some(idx);
                                    cx.notify();
                                }
                            } else if this.hovered_index == Some(idx) {
                                this.hovered_index = None;
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(crate::config::text_color())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(pkg.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(crate::config::text_color_alpha(0x88))
                                .whitespace_nowrap()
                                .child(format!("{} → {}", pkg.current, pkg.next)),
                        ),
                );
            }
            list.into_any_element()
        };

        let panel = PopupLifecycle::attach_swipe_handlers(
            self.popup
                .corners
                .apply_bottom_rounding(
                    div()
                        .id("updates-widget-panel")
                        .track_focus(&self.focus_handle)
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            this.handle_key_down(event, window, cx);
                        }))
                        .w(px(UPDATES_WIDGET_WIDTH))
                        .h_full()
                        .bg(crate::config::background_color())
                        .px(px(PADDING_X))
                        .pt(px(PADDING_TOP))
                        .pb(px(PADDING_BOTTOM))
                        .flex()
                        .flex_col()
                        .gap(px(GAP)),
                ),
            cx,
            |w| &mut w.popup,
        )
        .child(header)
        .child(status_card)
        .when_some(action_row, |el, row| el.child(row))
        .child(divider)
        .child(list_section);

        // Blink the whole updates menu while pacman is waiting for a Yes/No answer,
        // stopping as soon as the user responds.
        let panel = if is_awaiting_confirm {
            panel
                .with_animation(
                    "updates-confirm-blink",
                    gpui::Animation::new(Duration::from_millis(800)).repeat(),
                    |el, delta| {
                        let wave = (delta * std::f32::consts::TAU).sin();
                        let opacity = 0.6 + 0.4 * (0.5 + 0.5 * wave);
                        el.opacity(opacity)
                    },
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };

        self.popup
            .wrap_panel("updates-widget-body", self.window_height, panel)
    }
}
