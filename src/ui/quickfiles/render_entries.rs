use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use gpui::{prelude::*, *};

use super::files::{
    label, relative_time, DateRange, ENTRY_GAP, ENTRY_ICON_WIDTH, FOLDER_BUTTON_WIDTH,
    GROUP_HEADER, NEW_DOWNLOAD_HIGHLIGHT_DURATION, NEW_STAR_WIDTH, RECENT_ROW, ROW, ROW_PAD_X,
    SUB_FONT, UNDERLINE_HEIGHT,
};
use super::icons::{file_icon, resolve_file_icon, DraggedFile};
use super::Quickfiles;

pub(super) fn row() -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .h(px(ROW))
        .flex_none()
        .px(px(ROW_PAD_X))
        .rounded_md()
        .overflow_hidden()
        .cursor_pointer()
        .hover(|d| d.bg(crate::config::text_color_alpha(0x1a)))
}

pub(super) fn selection_underline_fraction(
    index: usize,
    selected: usize,
    from: Option<usize>,
    progress: f32,
) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    if index == selected {
        if from.is_some() { progress } else { 1.0 }
    } else if Some(index) == from {
        if progress <= 0.5 {
            1.0
        } else {
            (1.0 - (progress - 0.5) * 2.0).clamp(0.0, 1.0)
        }
    } else {
        0.0
    }
}

impl Quickfiles {
    pub(super) fn render_files_list(
        &self,
        selection_from: Option<usize>,
        selection_progress: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let l = &self.list;
        let mut files = div()
            .id("files")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if l.entries.is_empty() {
            files = files.child(div().p_2().child(l.message.clone()));
        }

        let now = SystemTime::now();
        let highlight_active = self.highlight_until.is_some_and(|u| Instant::now() < u);
        let mut last_group: Option<DateRange> = None;

        for (i, e) in l.entries.iter().enumerate() {
            if !self.browse {
                let group = DateRange::from_time(e.date, now);
                if last_group != Some(group) {
                    last_group = Some(group);
                    files = files.child(
                        div()
                            .h(px(GROUP_HEADER))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(8.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(crate::config::text_color_alpha(0x88))
                            .child(group.label()),
                    );
                }
            }
            let (icon, icon_color) = file_icon(&e.path, e.folder);
            let icon_path = resolve_file_icon(&e.path, e.folder);
            let icon_el = if let Some(path) = icon_path.clone() {
                img(path).w(px(16.)).h(px(16.)).flex_none().into_any_element()
            } else {
                div()
                    .w(px(ENTRY_ICON_WIDTH))
                    .flex()
                    .justify_center()
                    .flex_none()
                    .text_color(icon_color)
                    .child(icon)
                    .into_any_element()
            };
            let text = if self.browse {
                div().flex_1().min_w_0().truncate().child(label(&e.path))
            } else {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(label(&e.path)))
                    .child(if e.downloading {
                        div()
                            .text_size(px(SUB_FONT))
                            .text_color(crate::config::accent_color())
                            .child("Downloading…")
                    } else {
                        div()
                            .text_size(px(SUB_FONT))
                            .text_color(crate::config::text_color_alpha(0x88))
                            .child(relative_time(e.date, now))
                    })
            };
            let drag_file = DraggedFile {
                path: e.path.clone(),
                folder: e.folder,
                name: label(&e.path),
                icon,
                icon_path,
            };
            let is_new_download =
                highlight_active && !self.browse && self.new_downloads.contains(&e.path);
            let underline =
                selection_underline_fraction(i, self.selected, selection_from, selection_progress);

            let downloading_indicator: Option<AnyElement> = e.downloading.then(|| {
                div()
                    .flex_none()
                    .w(px(NEW_STAR_WIDTH))
                    .flex()
                    .justify_end()
                    .text_size(px(12.))
                    .text_color(crate::config::accent_color())
                    .child(div().relative().child("↓").with_animation(
                        ("downloading-indicator", i),
                        Animation::new(Duration::from_millis(900)).repeat(),
                        |el, delta| {
                            let wave = (delta * std::f32::consts::TAU).sin();
                            el.top(px(wave * 2.5)).opacity(0.55 + 0.45 * (0.5 + 0.5 * wave))
                        },
                    ))
                    .into_any_element()
            });
            let new_star: Option<AnyElement> = (!e.downloading && is_new_download).then(|| {
                div()
                    .flex_none()
                    .w(px(NEW_STAR_WIDTH))
                    .flex()
                    .justify_end()
                    .text_size(px(12.))
                    .text_color(crate::config::highlight_color())
                    .child(div().relative().child("✦").with_animation(
                        ("new-download-star", i),
                        Animation::new(NEW_DOWNLOAD_HIGHLIGHT_DURATION),
                        |el, delta| {
                            let phase = (delta * 6.0).fract();
                            let lift = (phase * std::f32::consts::PI).sin() * 5.0;
                            let fade = ((1.0 - delta) / 0.15).clamp(0.0, 1.0);
                            el.top(px(-lift)).opacity(fade)
                        },
                    ))
                    .into_any_element()
            });
            let open_folder_path = e.path.clone();
            let folder_button: Option<AnyElement> = (!self.browse).then(|| {
                div()
                    .id(("open-folder", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(FOLDER_BUTTON_WIDTH))
                    .flex_none()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(crate::config::accent_color())
                    .hover(|d| d.bg(crate::config::text_color_alpha(0x1a)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        let open_path = open_folder_path.clone();
                        cx.background_executor()
                            .spawn(async move {
                                let dir = open_path
                                    .parent()
                                    .map(Path::to_path_buf)
                                    .unwrap_or(open_path);
                                let _ = std::process::Command::new("xdg-open").arg(dir).status();
                            })
                            .detach();
                        s.start_close(w, cx);
                    }))
                    .child(
                        svg()
                            .path("icons/folder.svg")
                            .size(px(14.))
                            .text_color(crate::config::accent_color()),
                    )
                    .into_any_element()
            });

            let entry = row()
                .id(("entry", i))
                .when(!self.browse, |d| d.h(px(RECENT_ROW)))
                .gap(px(ENTRY_GAP))
                .child(icon_el)
                .child(text)
                .when_some(downloading_indicator, |d, ind| d.child(ind))
                .when_some(new_star, |d, star| d.child(star))
                .when_some(folder_button, |d, button| d.child(button))
                .when(underline > 0.001, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .bottom(px(0.))
                            .h(px(UNDERLINE_HEIGHT))
                            .w(relative(underline))
                            .rounded_full()
                            .bg(crate::config::accent_color()),
                    )
                })
                .on_click(cx.listener(move |s, event: &ClickEvent, w, cx| {
                    s.choose(i, false, event.modifiers().control, w, cx)
                }))
                .on_drag(drag_file, |drag, _, _, cx| {
                    cx.new(|_| DraggedFile {
                        path: drag.path.clone(),
                        folder: drag.folder,
                        name: drag.name.clone(),
                        icon: drag.icon,
                        icon_path: drag.icon_path.clone(),
                    })
                })
                .external_drag_payload(|drag: &DraggedFile, _, _| {
                    Some(ExternalDragPayload::Files(FileDragPaths::new([(
                        drag.path.clone(),
                        drag.folder,
                    )])))
                });
            files = files.child(entry);
        }

        files
    }
}
