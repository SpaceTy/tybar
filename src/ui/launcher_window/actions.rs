use std::sync::Arc;
use std::time::Instant;

use futures::StreamExt;
use gpui::{Context, KeyDownEvent, Window};

use crate::launcher::{launch_application, query_applications, AppEntry, DEFAULT_QUERY_LIMIT};
use crate::ui::cast_preview;

use super::sizing::launcher_visible_range;
use super::LauncherWidget;

fn pop_word(s: &mut String) {
    while s.ends_with(char::is_whitespace) {
        s.pop();
    }
    while let Some(ch) = s.chars().last() {
        if ch.is_whitespace() {
            break;
        }
        s.pop();
    }
}

impl LauncherWidget {
    pub(super) fn activate_app(&mut self, app: &AppEntry) {
        if let Some(choice) = &mut self.choice {
            if let Some(reply) = choice.reply.take() {
                let value = if let Some(checked) = &mut choice.checked {
                    if checked.is_empty() {
                        checked.push(app.identifier.clone());
                    }
                    serde_json::to_string(checked).unwrap()
                } else {
                    app.identifier.clone()
                };
                let _ = reply.send(value);
            }
        } else {
            launch_application(app, &self.query);
        }
    }

    pub(super) fn update_query(&mut self, cx: &mut Context<Self>) {
        self.query_seq = self.query_seq.wrapping_add(1);
        let seq = self.query_seq;
        let query = self.query.clone();
        self.selected_idx = 0;
        self.last_typed = Instant::now();
        self.cursor_visible = true;
        self.cached_target_size = None;
        if let Some(choice) = &self.choice {
            let needle = query.to_lowercase();
            self.results = choice
                .apps
                .iter()
                .filter(|app| {
                    app.name.to_lowercase().contains(&needle)
                        || app.identifier.to_lowercase().contains(&needle)
                })
                .cloned()
                .collect();
            cx.notify();
            return;
        }
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            query_applications(&query, DEFAULT_QUERY_LIMIT)
                .into_iter()
                .map(Arc::new)
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.query_seq == seq && this.is_open() {
                    this.results = results;
                    this.selected_idx = 0;
                    this.cached_target_size = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn load_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = self.choice.as_mut().and_then(|c| c.preview.as_mut()) else {
            return;
        };
        let label = self.results.get(self.selected_idx).map(|app| &app.identifier);
        if self.popup.is_closing() {
            preview.task = None;
            return;
        }
        if label == preview.label.as_ref() {
            return;
        }
        preview.task = None;
        preview.label = label.cloned();
        preview.failed = false;
        if let Some(old) = preview.frame.take() {
            let _ = window.drop_image(old);
        }
        let Some(label) = label.cloned() else { return };
        if !matches!(
            cast_preview::source(&label),
            cast_preview::Source::Window(_) | cast_preview::Source::Output(_)
        ) {
            return;
        }
        preview.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (owner, mut frames) = cast_preview::stream(label.clone());
            let _control = owner.await;
            loop {
                let frame = frames.next().await;
                let ended = frame.is_none();
                let keep = this
                    .update_in(cx, |this, window, cx| {
                        let Some(preview) = this.choice.as_mut().and_then(|c| c.preview.as_mut())
                        else {
                            return false;
                        };
                        if preview.label.as_ref() != Some(&label) || this.popup.is_closing() {
                            return false;
                        }
                        if let Some(old) = std::mem::replace(&mut preview.frame, frame) {
                            let _ = window.drop_image(old);
                        }
                        preview.failed = ended;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if ended || !keep {
                    break;
                }
            }
        }));
    }

    pub(super) fn toggle_source(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(checked) = self.choice.as_mut().and_then(|c| c.checked.as_mut()) else {
            return false;
        };
        if let Some(i) = checked.iter().position(|v| v == id) {
            checked.remove(i);
        } else {
            checked.push(id.to_owned());
        }
        cx.notify();
        true
    }

    fn launch_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(app) = self.results.get(self.selected_idx).cloned() {
            self.activate_app(&app);
            self.start_close(window, cx);
        }
    }

    pub(super) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if self.choice.as_ref().is_some_and(|choice| choice.consent)
            && !matches!(key, "escape" | "enter" | "up" | "down")
        {
            return;
        }
        if key == "space" {
            if let Some(app) = self.results.get(self.selected_idx).cloned() {
                if self.toggle_source(&app.identifier, cx) {
                    return;
                }
            }
        }
        match key {
            "escape" => self.start_close(window, cx),
            "enter" => self.launch_selected(window, cx),
            "down" if !self.results.is_empty() => {
                let prev = launcher_visible_range(self.results.len(), self.selected_idx).0;
                self.selected_idx = (self.selected_idx + 1).min(self.results.len() - 1);
                if launcher_visible_range(self.results.len(), self.selected_idx).0 != prev {
                    self.cached_target_size = None;
                }
                cx.notify();
            }
            "up" if self.selected_idx > 0 => {
                let prev = launcher_visible_range(self.results.len(), self.selected_idx).0;
                self.selected_idx -= 1;
                if launcher_visible_range(self.results.len(), self.selected_idx).0 != prev {
                    self.cached_target_size = None;
                }
                cx.notify();
            }
            "backspace" => {
                if event.keystroke.modifiers.control {
                    pop_word(&mut self.query);
                } else {
                    self.query.pop();
                }
                self.update_query(cx);
            }
            "delete" if event.keystroke.modifiers.control => {
                pop_word(&mut self.query);
                self.update_query(cx);
            }
            _ => {
                if !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform
                {
                    if let Some(ch) = &event.keystroke.key_char {
                        self.query.push_str(ch);
                        self.update_query(cx);
                    } else if key.len() == 1 {
                        self.query.push_str(key);
                        self.update_query(cx);
                    }
                }
            }
        }
    }
}
