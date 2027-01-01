use gpui::{prelude::*, *};

use super::files::{directory, preserve_filename, FONT, GAP, HEADER, PAD, PLACE_GAP, PLACE_ICON_GAP};
use super::render_entries::row;
use super::Quickfiles;

impl Quickfiles {
    fn render_places(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = &self.list;
        let mut places = div()
            .id("places")
            .w(px(l.sidebar))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(PLACE_GAP));
        for (i, (title, path, icon_path)) in l.places.iter().enumerate() {
            let q = directory(path);
            let open_path = path.clone();
            let active = l.query == q;
            places = places.child(
                row()
                    .id(i)
                    .gap(px(PLACE_ICON_GAP))
                    .border(px(0.5))
                    .border_color(if active {
                        crate::config::accent_color()
                    } else {
                        crate::config::text_color_alpha(0x22)
                    })
                    .when(active, |d| d.bg(crate::config::accent_color_alpha(0x22)))
                    .text_color(crate::config::accent_color())
                    .when_some(icon_path.clone(), |el, p| {
                        el.child(img(p).w(px(16.)).h(px(16.)).flex_none())
                    })
                    .child(div().truncate().child(title.clone()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.selected_place = i;
                        s.list.query = if s.save {
                            preserve_filename(&s.list.query, &q)
                        } else {
                            q.clone()
                        };
                        s.refresh(cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, _, w, cx| {
                            let path = open_path.clone();
                            cx.background_executor()
                                .spawn(async move {
                                    let _ =
                                        std::process::Command::new("xdg-open").arg(path).status();
                                })
                                .detach();
                            s.start_close(w, cx);
                        }),
                    ),
            );
        }
        places
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = &self.list;
        div()
            .id("path-bar")
            .flex()
            .items_center()
            .h(px(HEADER))
            .px(px(10.))
            .rounded_lg()
            .bg(crate::config::text_color_alpha(0x0d))
            .overflow_hidden()
            .gap(px(GAP))
            .cursor_text()
            .on_click(cx.listener(|s, _, w, cx| {
                w.focus(&s.focus, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .justify_center()
                    .child(if self.confirm_overwrite.is_some() {
                        div()
                            .truncate()
                            .child("File exists — press Enter again to replace".to_string())
                            .into_any_element()
                    } else if self.browse {
                        let q = &l.query;
                        let cur = self.cursor.min(q.len());
                        let cur = if q.is_char_boundary(cur) { cur } else { q.len() };
                        let sel = self
                            .selection_anchor
                            .filter(|&a| a <= q.len() && q.is_char_boundary(a) && a != cur)
                            .map(|a| (a.min(cur), a.max(cur)));
                        let cursor_bar = div()
                            .w(px(1.))
                            .h(px(15.))
                            .flex_none()
                            .when(self.cursor_visible, |c| c.bg(crate::config::text_color()));
                        let mut line = div().flex().items_center().min_w_0().overflow_hidden();
                        if let Some((start, end)) = sel {
                            let before = q[..start].to_string();
                            let selected = q[start..end].to_string();
                            let after = q[end..].to_string();
                            line = line.child(before).child(
                                div()
                                    .bg(crate::config::accent_color_alpha(0x55))
                                    .child(selected),
                            );
                            line = if cur == start {
                                line.child(cursor_bar).child(after)
                            } else {
                                line.child(after).child(cursor_bar)
                            };
                        } else {
                            line = line
                                .child(q[..cur].to_string())
                                .child(cursor_bar)
                                .child(q[cur..].to_string());
                        }
                        line.into_any_element()
                    } else {
                        div().into_any_element()
                    }),
            )
    }
}

impl Render for Quickfiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.popup.is_closing() {
            let extra_width = self.popup.corners.extra_width();
            let (target_w, target_h) = match self.cached_target_size {
                Some(size) => size,
                None => {
                    let size = (
                        self.list.layout_width(window) + extra_width,
                        self.list.height(),
                    );
                    self.cached_target_size = Some(size);
                    size
                }
            };
            self.resize_anim.tick(target_w, target_h, window, cx);
        }
        if self.selection_anim.is_animating() {
            self.selection_anim.tick(window, cx);
            if !self.selection_anim.is_animating() {
                self.selection_from = None;
            }
        }

        let selection_progress = self.selection_anim.value();
        let selection_from = self.selection_from;
        let show_sidebar = self.list.sidebar > 0.;
        let places = self.render_places(cx);
        let files = self.render_files_list(selection_from, selection_progress, cx);
        let header = self.render_header(cx);

        let body = self
            .popup
            .panel_body("quickfiles", cx)
            .track_focus(&self.focus)
            .p(px(PAD))
            .gap(px(GAP))
            .text_size(px(FONT))
            .on_key_down(cx.listener(Self::key))
            .when(self.browse, |d| d.child(header))
            .child(
                div()
                    .flex()
                    .gap(px(GAP))
                    .flex_1()
                    .min_h_0()
                    .when(show_sidebar, |d| d.child(places))
                    .child(files),
            );

        self.popup.wrap_viewport("quickfiles-widget", window, body)
    }
}
