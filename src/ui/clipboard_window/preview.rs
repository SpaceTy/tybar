use std::path::{Path, PathBuf};

use gpui::prelude::*;
use gpui::{div, img, px, ObjectFit};

use crate::clipboard::ClipboardEntry;

use super::{CLIPBOARD_PADDING, CLIPBOARD_PREVIEW_WIDTH};

pub(super) fn image_preview_path(entry: &ClipboardEntry) -> Option<PathBuf> {
    if entry.preview.trim().is_empty() {
        return None;
    }
    let path = Path::new(entry.preview.trim());
    if (entry.preview_type == "file" || is_image_ext(path)) && path.is_file() {
        return Some(path.to_path_buf());
    }
    None
}

fn is_image_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
    )
}

pub(super) fn preview_line(entry: &ClipboardEntry) -> String {
    let source = if !entry.text.trim().is_empty() {
        &entry.text
    } else {
        &entry.preview
    };
    let collapsed = source.replace(['\r', '\n', '\t'], " ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return if entry.preview_type == "file" {
            "[Image]".to_string()
        } else {
            "[Empty]".to_string()
        };
    }
    if trimmed.chars().count() > 52 {
        let mut s: String = trimmed.chars().take(52).collect();
        s.push('…');
        s
    } else {
        trimmed.to_string()
    }
}

pub(super) fn render_image_preview(
    path: PathBuf,
    prev_path: Option<PathBuf>,
    scroll_t: f32,
    scroll_dir: f32,
    panel_h: f32,
    preview_w: f32,
) -> impl IntoElement {
    let scrolling = prev_path.is_some() && scroll_t < 0.999;

    let preview_content = div()
        .relative()
        .flex_none()
        .w(px(CLIPBOARD_PREVIEW_WIDTH))
        .h_full()
        .overflow_hidden()
        .when(scrolling, |inner| {
            let old_path = prev_path.clone().unwrap();
            inner
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(-scroll_dir * panel_h * scroll_t))
                        .w(px(CLIPBOARD_PREVIEW_WIDTH))
                        .h(px(panel_h))
                        .p(px(CLIPBOARD_PADDING))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(old_path)
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                                .rounded(px(8.0)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(scroll_dir * panel_h * (1.0 - scroll_t)))
                        .w(px(CLIPBOARD_PREVIEW_WIDTH))
                        .h(px(panel_h))
                        .p(px(CLIPBOARD_PADDING))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(path.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                                .rounded(px(8.0)),
                        ),
                )
        })
        .when(!scrolling, |inner| {
            inner.child(
                div()
                    .w_full()
                    .h_full()
                    .p(px(CLIPBOARD_PADDING))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(path)
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(8.0)),
                    ),
            )
        });

    div()
        .flex_none()
        .w(px(preview_w))
        .h_full()
        .overflow_hidden()
        .flex()
        .flex_row()
        .justify_end()
        .child(preview_content)
}
