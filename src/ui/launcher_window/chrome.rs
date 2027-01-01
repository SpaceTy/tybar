use gpui::prelude::*;
use gpui::{div, img, px, Context};

use crate::ui::cast_preview;
use crate::ui::clipboard_window::CLIPBOARD_PREVIEW_WIDTH;

use super::sizing::{LAUNCHER_PADDING, LAUNCHER_SEARCH_HEIGHT, SEARCH_PLACEHOLDER};
use super::{CastPreview, LauncherWidget};

pub(super) fn render_cast_preview_pane(preview: &CastPreview, identifier: &str) -> gpui::Div {
    let pane = div()
        .w(px(CLIPBOARD_PREVIEW_WIDTH))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .p(px(LAUNCHER_PADDING))
        .text_size(px(13.))
        .text_color(crate::config::text_color_alpha(0xaa));
    match (cast_preview::source(identifier), preview.frame.as_ref()) {
        (cast_preview::Source::Unknown, _) => pane.child("Preview unavailable"),
        (_, Some(image)) => pane.child(
            img(image.clone())
                .size_full()
                .object_fit(gpui::ObjectFit::Contain),
        ),
        (cast_preview::Source::Dynamic, _) => pane.child("Blank until a target is set"),
        (_, None) if preview.failed => pane.child("Preview unavailable"),
        (_, None) => pane.child("Loading preview…"),
    }
}

impl LauncherWidget {
    pub(super) fn render_search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let search_text = if self.query.is_empty() {
            self.choice
                .as_ref()
                .map(|c| c.title.to_string())
                .unwrap_or_else(|| SEARCH_PLACEHOLDER.to_string())
        } else {
            self.query.clone()
        };
        let search_color = if self.query.is_empty() {
            crate::config::text_color_alpha(0x66)
        } else {
            crate::config::text_color()
        };
        let checked_count = self
            .choice
            .as_ref()
            .and_then(|c| c.checked.as_ref())
            .map(Vec::len);

        div()
            .w_full()
            .h(px(LAUNCHER_SEARCH_HEIGHT))
            .flex_none()
            .px(px(14.))
            .flex()
            .flex_row()
            .items_center()
            .overflow_hidden()
            .rounded(px(10.))
            .bg(crate::config::text_color_alpha(0x08))
            .border_1()
            .border_color(crate::config::text_color_alpha(0x0f))
            .text_size(px(13.))
            .text_color(search_color)
            .when_some(checked_count, |el, count| {
                el.child(
                    div()
                        .id("share-selected")
                        .flex_none()
                        .mr(px(10.))
                        .text_color(crate::config::accent_color())
                        .cursor_pointer()
                        .child(format!("Share ({count})"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(choice) = &mut this.choice {
                                if let Some(ids) =
                                    choice.checked.as_ref().filter(|v| !v.is_empty())
                                {
                                    if let Some(reply) = choice.reply.take() {
                                        let _ = reply.send(serde_json::to_string(ids).unwrap());
                                    }
                                    this.start_close(window, cx);
                                }
                            }
                        })),
                )
            })
            .when(self.query.is_empty(), |el| {
                el.child(
                    div()
                        .w(px(1.5))
                        .h(px(16.))
                        .flex_none()
                        .mr(px(1.))
                        .when(self.cursor_visible, |c| c.bg(crate::config::text_color())),
                )
                .child(div().min_w_0().truncate().child(search_text.clone()))
            })
            .when(!self.query.is_empty(), |el| {
                el.child(div().min_w_0().truncate().child(search_text))
                    .child(
                        div()
                            .w(px(1.5))
                            .h(px(16.))
                            .flex_none()
                            .ml(px(1.))
                            .when(self.cursor_visible, |c| c.bg(crate::config::text_color())),
                    )
            })
    }
}
