use std::time::Instant;

use gpui::{ClipboardItem, Context, KeyDownEvent, Window};

use super::files::{directory, preserve_filename};
use super::Quickfiles;

impl Quickfiles {
    fn prev_char_boundary(s: &str, idx: usize) -> usize {
        let idx = idx.min(s.len());
        s[..idx].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn next_char_boundary(s: &str, idx: usize) -> usize {
        let idx = idx.min(s.len());
        s[idx..]
            .chars()
            .next()
            .map(|c| idx + c.len_utf8())
            .unwrap_or(s.len())
    }

    fn prev_word_boundary(s: &str, idx: usize) -> usize {
        let mut i = idx.min(s.len());
        let is_sep = |c: char| c.is_whitespace() || c == '/' || c == '-' || c == '_' || c == '.';
        while i > 0 {
            let p = Self::prev_char_boundary(s, i);
            if !is_sep(s[p..i].chars().next().unwrap_or(' ')) {
                break;
            }
            i = p;
        }
        while i > 0 {
            let p = Self::prev_char_boundary(s, i);
            if is_sep(s[p..i].chars().next().unwrap_or(' ')) {
                break;
            }
            i = p;
        }
        i
    }

    fn next_word_boundary(s: &str, idx: usize) -> usize {
        let mut i = idx.min(s.len());
        let len = s.len();
        let is_sep = |c: char| c.is_whitespace() || c == '/' || c == '-' || c == '_' || c == '.';
        while i < len {
            let ch = s[i..].chars().next().unwrap_or(' ');
            if is_sep(ch) {
                break;
            }
            i += ch.len_utf8();
        }
        while i < len {
            let ch = s[i..].chars().next().unwrap_or(' ');
            if !is_sep(ch) {
                break;
            }
            i += ch.len_utf8();
        }
        i
    }

    fn clamp_cursor(&mut self) {
        let len = self.list.query.len();
        if self.cursor > len || !self.list.query.is_char_boundary(self.cursor) {
            self.cursor = len;
        }
        if let Some(a) = self.selection_anchor {
            if a > len || !self.list.query.is_char_boundary(a) {
                self.selection_anchor = None;
            }
        }
    }

    fn reset_cursor_to_end(&mut self) {
        self.cursor = self.list.query.len();
        self.selection_anchor = None;
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.selection_anchor?;
        (a != self.cursor).then_some((a.min(self.cursor), a.max(self.cursor)))
    }

    fn delete_selection(&mut self) -> bool {
        self.clamp_cursor();
        let Some((start, end)) = self.selection_range() else {
            return false;
        };
        self.list.query.drain(start..end);
        self.cursor = start;
        self.selection_anchor = None;
        true
    }

    fn move_cursor(&mut self, next: usize, extend: bool) {
        self.clamp_cursor();
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor = next.min(self.list.query.len());
        self.last_typed = Instant::now();
        self.cursor_visible = true;
    }

    fn insert_text(&mut self, text: &str) {
        self.delete_selection();
        self.clamp_cursor();
        self.list.query.insert_str(self.cursor, text);
        self.cursor += text.len();
    }

    pub(super) fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        match k.key.as_str() {
            "escape" => return self.start_close(w, cx),
            "enter" if self.save => return self.save_path(w, cx),
            "enter" => return self.choose(self.selected, false, k.modifiers.control, w, cx),
            "delete" if !k.modifiers.control => {
                if self.selected < self.list.entries.len() {
                    let entry = self.list.entries.remove(self.selected);
                    self.cached_target_size = None;
                    if self.selected >= self.list.entries.len() && self.selected > 0 {
                        self.selected -= 1;
                    }
                    self.reset_selection_animation();
                    let path = entry.path;
                    cx.background_executor()
                        .spawn(async move {
                            let _ = std::process::Command::new("gio")
                                .arg("trash")
                                .arg(path)
                                .status();
                        })
                        .detach();
                    cx.notify();
                }
                return;
            }
            "k" | "j" if k.modifiers.control && k.modifiers.shift && self.browse => {
                if !self.list.places.is_empty() {
                    let max = self.list.places.len().saturating_sub(1);
                    self.selected_place = if k.key == "k" {
                        self.selected_place.saturating_sub(1)
                    } else {
                        (self.selected_place + 1).min(max)
                    };
                    let dir = directory(&self.list.places[self.selected_place].1);
                    self.list.query = if self.save {
                        preserve_filename(&self.list.query, &dir)
                    } else {
                        dir
                    };
                    self.refresh(cx);
                }
                return;
            }
            "up" | "down" => {
                let max = self.list.entries.len().saturating_sub(1);
                let next = if k.key == "up" {
                    self.selected.saturating_sub(1)
                } else {
                    (self.selected + 1).min(max)
                };
                self.select(next, w, cx);
                self.scroll.scroll_to_item(self.selected);
                cx.notify();
                return;
            }
            "k" | "j" if k.modifiers.control => {
                let max = self.list.entries.len().saturating_sub(1);
                let next = if k.key == "k" {
                    self.selected.saturating_sub(1)
                } else {
                    (self.selected + 1).min(max)
                };
                self.select(next, w, cx);
                self.scroll.scroll_to_item(self.selected);
                cx.notify();
                return;
            }
            _ if !self.browse => return,
            "tab" => {
                self.choose(self.selected, true, false, w, cx);
                self.reset_cursor_to_end();
                return;
            }
            "a" if k.modifiers.control => {
                self.selection_anchor = Some(0);
                self.cursor = self.list.query.len();
                self.last_typed = Instant::now();
                self.cursor_visible = true;
                cx.notify();
                return;
            }
            "c" if k.modifiers.control => {
                self.clamp_cursor();
                let text = self
                    .selection_range()
                    .map(|(s, e)| self.list.query[s..e].to_string())
                    .unwrap_or_else(|| self.list.query.clone());
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                return;
            }
            "x" if k.modifiers.control => {
                self.clamp_cursor();
                if let Some((s, e)) = self.selection_range() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.list.query[s..e].to_string()));
                    self.delete_selection();
                } else {
                    return;
                }
            }
            "left" | "right" => {
                self.clamp_cursor();
                let left = k.key == "left";
                let next = match (!k.modifiers.shift).then(|| self.selection_range()).flatten() {
                    Some((s, e)) => if left { s } else { e },
                    None => match (k.modifiers.control, left) {
                        (true, true) => Self::prev_word_boundary(&self.list.query, self.cursor),
                        (true, false) => Self::next_word_boundary(&self.list.query, self.cursor),
                        (false, true) => Self::prev_char_boundary(&self.list.query, self.cursor),
                        (false, false) => Self::next_char_boundary(&self.list.query, self.cursor),
                    },
                };
                self.move_cursor(next, k.modifiers.shift);
                cx.notify();
                return;
            }
            "home" => {
                self.move_cursor(0, k.modifiers.shift);
                cx.notify();
                return;
            }
            "end" => {
                let len = self.list.query.len();
                self.move_cursor(len, k.modifiers.shift);
                cx.notify();
                return;
            }
            "backspace" if k.modifiers.control => {
                if !self.delete_selection() {
                    let prev = Self::prev_word_boundary(&self.list.query, self.cursor);
                    self.list.query.drain(prev..self.cursor);
                    self.cursor = prev;
                }
            }
            "delete" if k.modifiers.control => {
                if !self.delete_selection() {
                    let next = Self::next_word_boundary(&self.list.query, self.cursor);
                    self.list.query.drain(self.cursor..next);
                }
            }
            "backspace" => {
                if !self.delete_selection() && self.cursor > 0 {
                    let prev = Self::prev_char_boundary(&self.list.query, self.cursor);
                    self.list.query.drain(prev..self.cursor);
                    self.cursor = prev;
                }
            }
            "delete" => {
                if !self.delete_selection() && self.cursor < self.list.query.len() {
                    let next = Self::next_char_boundary(&self.list.query, self.cursor);
                    self.list.query.drain(self.cursor..next);
                }
            }
            "l" if k.modifiers.control => {
                self.list.query.clear();
                self.reset_cursor_to_end();
            }
            "v" if k.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.insert_text(text.trim());
                }
            }
            "space" => self.insert_text(" "),
            _ if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform => {
                if let Some(ch) = &k.key_char {
                    self.insert_text(ch);
                } else {
                    return;
                }
            }
            _ => return,
        }
        self.refresh(cx);
    }
}
