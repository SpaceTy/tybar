mod editing;
mod files;
mod icons;
mod listing;
mod render;
mod render_entries;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{Context, FocusHandle, ScrollHandle, Subscription, Task, Window};

use crate::ui::popup::{
    PopupCorners, PopupLifecycle, PopupWidget, ProgressAnimator, ResizeAnimator,
};

pub use files::{downloads_directory, snapshot_downloads};
pub use listing::Listing;

use files::{directory, expand, scan, NEW_DOWNLOAD_HIGHLIGHT_DURATION, SELECTION_ANIM_DURATION};

pub struct Quickfiles {
    pub browse: bool,
    pub(super) list: Listing,
    pub(super) selected: usize,
    pub(super) selected_place: usize,
    pub(super) focus: FocusHandle,
    pub(super) popup: PopupLifecycle,
    _activation: Subscription,
    read: Option<Task<()>>,
    pub(super) scroll: ScrollHandle,
    pub(super) cursor_visible: bool,
    pub(super) last_typed: Instant,
    pub(super) cursor: usize,
    pub(super) selection_anchor: Option<usize>,
    pub(super) new_downloads: HashSet<PathBuf>,
    pub(super) highlight_until: Option<Instant>,
    pub(super) selection_from: Option<usize>,
    pub(super) selection_anim: ProgressAnimator,
    pub(super) cached_target_size: Option<(f32, f32)>,
    pub(super) resize_anim: ResizeAnimator,
    pick_tx: Option<tokio::sync::oneshot::Sender<Option<PathBuf>>>,
    pub(super) save: bool,
    pub(super) confirm_overwrite: Option<PathBuf>,
}

impl PopupWidget for Quickfiles {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl Drop for Quickfiles {
    fn drop(&mut self) {
        if let Some(tx) = self.pick_tx.take() {
            let _ = tx.send(None);
        }
    }
}

impl Quickfiles {
    pub fn new(
        list: Listing,
        corners: PopupCorners,
        new_downloads: HashSet<PathBuf>,
        pick_tx: Option<tokio::sync::oneshot::Sender<Option<PathBuf>>>,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let highlight_until = (!list.browse && !new_downloads.is_empty())
            .then(|| Instant::now() + NEW_DOWNLOAD_HIGHLIGHT_DURATION);
        let requires_input = pick_tx.is_some();
        let initial_cursor = list.query.len();
        let this = Self {
            browse: list.browse,
            list,
            selected: 0,
            selected_place: 0,
            focus,
            popup: PopupLifecycle::new(window, corners).with_close_on_unfocus(!requires_input),
            _activation: PopupLifecycle::observe::<Self>(window, cx),
            read: None,
            scroll: ScrollHandle::new(),
            cursor_visible: true,
            last_typed: Instant::now(),
            cursor: initial_cursor,
            selection_anchor: None,
            new_downloads,
            highlight_until,
            selection_from: None,
            selection_anim: ProgressAnimator::new(1.0),
            cached_target_size: None,
            resize_anim: ResizeAnimator::default(),
            pick_tx,
            save,
            confirm_overwrite: None,
        };
        if this.browse {
            cx.spawn_in(window, async move |this, cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let keep_going = this
                    .update_in(cx, |this, _, cx| {
                        if this.popup.is_closing() {
                            return false;
                        }
                        let next_visible =
                            if this.last_typed.elapsed() >= Duration::from_millis(500) {
                                !this.cursor_visible
                            } else {
                                true
                            };
                        if next_visible != this.cursor_visible {
                            this.cursor_visible = next_visible;
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            })
            .detach();
        }
        this
    }

    pub fn start_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(w, cx);
    }

    pub(super) fn reset_selection_animation(&mut self) {
        self.selection_from = None;
        self.selection_anim = ProgressAnimator::new(1.0);
    }

    pub(super) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index == self.selected {
            return;
        }
        self.selection_from = Some(self.selected);
        self.selected = index;
        self.selection_anim = ProgressAnimator::new(0.0);
        self.selection_anim
            .animate_to(1.0, SELECTION_ANIM_DURATION, true, window, cx);
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.confirm_overwrite = None;
        self.selected = 0;
        self.reset_selection_animation();
        self.last_typed = Instant::now();
        self.cursor_visible = true;
        self.scroll = ScrollHandle::new();
        self.list.entries.clear();
        self.list.message.clear();
        let query = self.list.query.clone();
        let task = cx
            .background_executor()
            .spawn(async move { scan(&query, true) });
        self.read = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.list.set(result);
                s.cached_target_size = None;
                cx.notify()
            });
        }));
        cx.notify();
    }

    pub(super) fn choose(
        &mut self,
        i: usize,
        complete: bool,
        use_default_app: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.list.entries.get(i) else { return };
        if complete || (e.folder && !use_default_app) {
            self.list.query = if e.folder {
                directory(&e.path)
            } else {
                e.path.display().to_string()
            };
            self.refresh(cx);
        } else if e.folder {
            let path = e.path.clone();
            if let Some(tx) = self.pick_tx.take() {
                let _ = tx.send(Some(path));
            } else {
                cx.background_executor()
                    .spawn(async move {
                        let _ = std::process::Command::new("xdg-open").arg(path).status();
                    })
                    .detach();
            }
            self.start_close(w, cx);
        } else {
            let path = e.path.clone();
            if self.save {
                self.list.query = path.to_string_lossy().into_owned();
                self.save_path(w, cx);
                return;
            }
            if let Some(tx) = self.pick_tx.take() {
                let _ = tx.send(Some(path));
            } else {
                let cmd = if use_default_app { "xdg-open" } else { "nemo" };
                cx.background_executor()
                    .spawn(async move {
                        let _ = std::process::Command::new(cmd).arg(path).status();
                    })
                    .detach();
            }
            self.start_close(w, cx);
        }
    }

    pub(super) fn save_path(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let path = expand(Path::new(&self.list.query));
        if !path.is_absolute()
            || self.list.query.ends_with('/')
            || path.file_name().is_none()
            || !path.parent().is_some_and(Path::is_dir)
            || path.is_dir()
        {
            return;
        }
        if path.exists() && self.confirm_overwrite.as_ref() != Some(&path) {
            self.confirm_overwrite = Some(path);
            cx.notify();
            return;
        }
        if let Some(tx) = self.pick_tx.take() {
            let _ = tx.send(Some(path));
        }
        self.start_close(w, cx);
    }
}
