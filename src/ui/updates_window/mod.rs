mod pacman;
mod render;
mod sections;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Context, FocusHandle, KeyDownEvent, Subscription, Window};

use crate::ui::popup::{PopupCorners, PopupLifecycle, PopupWidget};

pub use pacman::{
    fetch_pending_updates, updates_widget_height, PackageUpdate, UpdatePhase, UpdatesState,
    UPDATES_WIDGET_WIDTH,
};

pub struct UpdatesWidget {
    shared_state: Arc<Mutex<UpdatesState>>,
    pub(super) updates: Vec<PackageUpdate>,
    pub(super) phase: UpdatePhase,
    pub(super) window_height: f32,
    pub(super) prompting_password: bool,
    pub(super) password_input: String,
    pub(super) hovered_index: Option<usize>,
    pub(super) focus_handle: FocusHandle,
    pub(super) popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for UpdatesWidget {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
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
            .push(PopupLifecycle::observe::<Self>(window, cx));

        if !already_fetched && matches!(initial_phase, UpdatePhase::Idle) {
            this.refresh(cx);
        }
        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn open_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn respond_to_prompt(&mut self, yes: bool, cx: &mut Context<Self>) {
        let UpdatePhase::AwaitingConfirm { progress, .. } = &self.phase else { return };
        let next_phase = UpdatePhase::Updating {
            progress: *progress,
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

    pub(super) fn cancel_password_prompt(&mut self, cx: &mut Context<Self>) {
        self.prompting_password = false;
        self.password_input.clear();
        cx.notify();
    }

    pub(super) fn submit_password(&mut self, cx: &mut Context<Self>) {
        let password = std::mem::take(&mut self.password_input);
        self.prompting_password = false;
        if password.is_empty() {
            cx.notify();
            return;
        }
        self.run_update_with_password(password, cx);
    }

    pub(super) fn handle_key_down(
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
            .spawn(async move { pacman::run_pacman_upgrade(shared, password, prompt_rx) })
            .detach();
    }
}
