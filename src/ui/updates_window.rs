use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, px, rgb, rgba, svg, App, ClickEvent, Context, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, Subscription, Window,
};

use crate::ui::{
    finish_swipe_close, update_swipe_close_drag, wrap_widget_animation_with_corners,
    WIDGET_CLOSE_DURATION,
};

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
    prompt_tx: Option<Sender<String>>,
}

impl Default for UpdatesState {
    fn default() -> Self {
        Self {
            updates: Vec::new(),
            phase: UpdatePhase::Idle,
            fetched: false,
            prompt_tx: None,
        }
    }
}

impl UpdatesState {
    pub fn needs_attention(&self) -> bool {
        matches!(self.phase, UpdatePhase::AwaitingConfirm { .. })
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
        + ACTION_ROW_HEIGHT
        + GAP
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
    mouse_down: bool,
    swipe_start: Option<(f32, Instant)>,
    was_active: bool,
    close_started: Option<Instant>,
    flush_right: bool,
    _subscriptions: Vec<Subscription>,
}

impl UpdatesWidget {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        shared_state: Arc<Mutex<UpdatesState>>,
        flush_right: bool,
    ) -> Self {
        let (initial_updates, initial_phase, already_fetched) = {
            let guard = shared_state.lock().unwrap();
            (guard.updates.clone(), guard.phase.clone(), guard.fetched)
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
            mouse_down: false,
            swipe_start: None,
            was_active: window.is_window_active(),
            close_started: None,
            flush_right,
            _subscriptions: Vec::new(),
        };

        // Sync UI with shared background state so closing the window never loses progress
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let snap = {
                    let guard = shared_state.lock().unwrap();
                    (guard.updates.clone(), guard.phase.clone())
                };
                let ok = this.update(cx, |this, cx| {
                    if this.updates != snap.0 || this.phase != snap.1 {
                        this.updates = snap.0;
                        this.phase = snap.1;
                        this.window_height = updates_widget_height(this.updates.len());
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
                return;
            }
            if !this.was_active {
                return;
            }
            if !this.mouse_down {
                this.start_close(window, cx);
                return;
            }

            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..10 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let should_stop = match this.update_in(cx, |this, window, cx| {
                        if window.is_window_active() {
                            return true;
                        }
                        if !this.mouse_down {
                            this.start_close(window, cx);
                            return true;
                        }
                        false
                    }) {
                        Ok(stop) => stop,
                        Err(_) => true,
                    };
                    if should_stop {
                        break;
                    }
                }
            })
            .detach();
        });
        this._subscriptions.push(activation_sub);

        // Only kick off an initial check if we haven't fetched yet and nothing is running
        if !already_fetched && matches!(initial_phase, UpdatePhase::Idle) {
            this.refresh(cx);
        }

        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_started.is_some() {
            return;
        }
        self.close_started = Some(Instant::now());
        cx.notify();

        let close_duration = WIDGET_CLOSE_DURATION;
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(close_duration).await;
            let _ = cx.update(|window, _| {
                window.remove_window();
            });
        })
        .detach();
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
                        return;
                    }
                    Err(err) => {
                        let mut guard = shared.lock().unwrap();
                        guard.prompt_tx = None;
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: format!("sudo failed ({err}); use Open CLI"),
                        };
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
                    }
                    Ok(status) => {
                        let msg = stderr_msg
                            .unwrap_or_else(|| format!("Update exited with status {}", status));
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: msg,
                        };
                    }
                    Err(err) => {
                        guard.phase = UpdatePhase::Finished {
                            ok: false,
                            message: format!("Update failed: {err}"),
                        };
                    }
                }
            })
            .detach();
    }

    fn finish_pointer(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.mouse_down = false;
        if let Some((start_y, _)) = self.swipe_start.take() {
            let end_y = event.position.y.as_f32();
            if finish_swipe_close(start_y, end_y) {
                self.start_close(window, cx);
            } else {
                cx.notify();
            }
        }
    }
}

fn header_icon_button(
    id: &'static str,
    icon_path: &'static str,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff1a)))
        .active(|s| s.opacity(0.7))
        .on_click(listener)
        .child(svg().path(icon_path).size(px(15.)).text_color(rgb(0xffffff)))
}

impl Render for UpdatesWidget {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let closing = self.close_started.is_some();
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
                        svg()
                            .path("icons/download.svg")
                            .size(px(16.))
                            .text_color(rgb(0x89b4fa)),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xffffff))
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
                        "updates-refresh",
                        "icons/refresh.svg",
                        cx.listener(|this, _, _, cx| {
                            this.refresh(cx);
                        }),
                    ))
                    .child(header_icon_button(
                        "updates-close",
                        "icons/close.svg",
                        cx.listener(|this, _, window, cx| {
                            this.start_close(window, cx);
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
                        0x89b4fa_u32,
                    )
                }
            }
            UpdatePhase::Checking => (
                "Checking for updates...".to_string(),
                "Running checkupdates".to_string(),
                Some(0.35),
                0x89b4fa_u32,
            ),
            UpdatePhase::Updating { progress, step } => (
                format!("Updating... {}%", (progress * 100.0).round() as u32),
                step.clone(),
                Some(*progress),
                0x89b4fa_u32,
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

        let status_card = div()
            .h(px(STATUS_CARD_HEIGHT))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(rgba(0xffffff0f))
            .flex()
            .flex_col()
            .justify_between()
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
                            .text_color(rgba(0xffffffa8))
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
                    .bg(rgba(0xffffff1a))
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

        // Actionable buttons: Run Update + Open CLI
        let is_awaiting_confirm = matches!(self.phase, UpdatePhase::AwaitingConfirm { .. });
        let is_updating = matches!(self.phase, UpdatePhase::Updating { .. });
        let update_label = if is_updating {
            "Updating..."
        } else if count > 0 {
            "Update All"
        } else {
            "Check Again"
        };

        let action_row = if is_awaiting_confirm {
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
                        .bg(rgba(0xa6e3a1cc))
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
                        .bg(rgba(0xf38ba8cc))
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
                .into_any_element()
        } else if self.prompting_password {
            let masked = if self.password_input.is_empty() {
                "Enter sudo password...".to_string()
            } else {
                "•".repeat(self.password_input.chars().count())
            };
            let text_color = if self.password_input.is_empty() {
                rgba(0xffffff66)
            } else {
                rgb(0xffffff)
            };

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
                        .bg(rgba(0xffffff14))
                        .border_1()
                        .border_color(rgba(0x89b4fa88))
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
                        .bg(rgba(0x89b4facc))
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
                        .bg(rgba(0xffffff1a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff28)))
                        .active(|s| s.opacity(0.75))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_password_prompt(cx);
                        }))
                        .child(
                            svg()
                                .path("icons/close.svg")
                                .size(px(13.))
                                .text_color(rgb(0xffffff)),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .h(px(ACTION_ROW_HEIGHT))
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(
                    div()
                        .id("updates-run-btn")
                        .flex_1()
                        .h_full()
                        .rounded(px(7.))
                        .bg(if is_updating {
                            rgba(0x89b4fa40)
                        } else {
                            rgba(0x89b4facc)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .active(|s| s.opacity(0.75))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_password_prompt(window, cx);
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0x11111b))
                                .child(update_label),
                        ),
                )
                .child(
                    div()
                        .id("updates-open-cli-btn")
                        .flex_1()
                        .h_full()
                        .rounded(px(7.))
                        .bg(rgba(0xffffff1a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff28)))
                        .active(|s| s.opacity(0.75))
                        .on_click(cx.listener(|this, _, window, cx| {
                            spawn_cli_updater();
                            this.start_close(window, cx);
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xffffff))
                                .child("Open CLI"),
                        ),
                )
                .into_any_element()
        };

        let divider = div()
            .h(px(DIVIDER_HEIGHT))
            .w_full()
            .bg(rgba(0xffffff1f));

        // Package list
        let list_section = if self.updates.is_empty() {
            div()
                .h(px(EMPTY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(rgba(0xffffff88))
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
                                .text_color(rgb(0xffffff))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(pkg.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgba(0xffffff88))
                                .whitespace_nowrap()
                                .child(format!("{} → {}", pkg.current, pkg.next)),
                        ),
                );
            }
            list.into_any_element()
        };

        let panel = div()
            .id("updates-widget-panel")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .w(px(UPDATES_WIDGET_WIDTH))
            .h_full()
            .bg(rgb(0x000000))
            .rounded_b(px(12.))
            .px(px(PADDING_X))
            .pt(px(PADDING_TOP))
            .pb(px(PADDING_BOTTOM))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.mouse_down = true;
                    this.swipe_start = Some((event.position.y.as_f32(), Instant::now()));
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some((start_y, _)) = this.swipe_start {
                    if update_swipe_close_drag(start_y, event.position.y.as_f32(), this.window_height)
                    {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event, window, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.finish_pointer(event, window, cx);
                }),
            )
            .child(header)
            .child(status_card)
            .child(action_row)
            .child(divider)
            .child(list_section);

        wrap_widget_animation_with_corners(
            "updates-widget-body",
            closing,
            self.window_height,
            self.flush_right,
            panel,
        )
    }
}
