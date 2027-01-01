pub mod sizing;

use std::collections::HashSet;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{div, px, rgba, Context, MouseButton, Render, Subscription, Window};

use crate::tray::{TrayMenu, TrayService};
use crate::ui::popup::{
    horizontal_divider, DynamicSize, PopupCorners, PopupLifecycle, PopupWidget,
};

pub use sizing::build_tray_menu_window_options;
use sizing::{
    collect_visible_rows, tray_menu_height, tray_menu_width, TRAY_MENU_EMPTY_HEIGHT,
    TRAY_MENU_GAP, TRAY_MENU_INDENT_PX, TRAY_MENU_PADDING, TRAY_MENU_ROW_HEIGHT, TRAY_MENU_ROW_PX,
    TRAY_MENU_SEP_HEIGHT,
};

pub struct TrayMenuPopup {
    pub menu: TrayMenu,
    tray_service: Arc<TrayService>,
    expanded: HashSet<i32>,
    hovered_id: Option<i32>,
    max_height: f32,
    size: DynamicSize,
    popup: PopupLifecycle,
    _subscriptions: Vec<Subscription>,
}

impl PopupWidget for TrayMenuPopup {
    fn popup_mut(&mut self) -> &mut PopupLifecycle {
        &mut self.popup
    }
}

impl TrayMenuPopup {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        menu: TrayMenu,
        tray_service: Arc<TrayService>,
        corners: PopupCorners,
        max_height: f32,
    ) -> Self {
        let mut this = Self {
            menu,
            tray_service,
            expanded: HashSet::new(),
            hovered_id: None,
            max_height,
            size: DynamicSize::default(),
            popup: PopupLifecycle::new(window, corners),
            _subscriptions: Vec::new(),
        };
        this.popup.prepare(window, cx);
        this._subscriptions
            .push(PopupLifecycle::observe::<Self>(window, cx));
        this
    }

    pub fn start_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.start_close(window, cx);
    }

    fn toggle_submenu(&mut self, id: i32, cx: &mut Context<Self>) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
        self.size.invalidate();
        cx.notify();
    }
}

impl Render for TrayMenuPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.size.sync(
            window,
            cx,
            self.popup.corners,
            self.popup.is_closing(),
            |window| {
                (
                    tray_menu_width(&self.menu.items, &self.expanded, window),
                    tray_menu_height(&self.menu.items, &self.expanded, self.max_height),
                )
            },
        );

        let mut rows = Vec::new();
        collect_visible_rows(&self.menu.items, &self.expanded, 0, &mut rows);

        let mut list = div()
            .id("tray-menu-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(TRAY_MENU_GAP))
            .overflow_y_scroll()
            .scrollbar_width(px(0.));

        if rows.is_empty() {
            list = list.child(
                div()
                    .flex_none()
                    .h(px(TRAY_MENU_EMPTY_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(TRAY_MENU_ROW_PX))
                    .text_color(crate::config::text_color_alpha(0x88))
                    .child("No actions"),
            );
        }

        for row in rows {
            if row.is_separator {
                list = list.child(
                    div()
                        .flex_none()
                        .h(px(TRAY_MENU_SEP_HEIGHT))
                        .w_full()
                        .flex()
                        .items_center()
                        .child(horizontal_divider()),
                );
                continue;
            }

            let id = row.id;
            let is_hovered = row.enabled && self.hovered_id == Some(id);
            let menu_key = self.menu.key.clone();
            let has_children = row.has_children;

            let mut item_el = div()
                .id(("tray-menu-item", id as usize))
                .flex_none()
                .h(px(TRAY_MENU_ROW_HEIGHT))
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .pl(px(TRAY_MENU_ROW_PX + row.depth as f32 * TRAY_MENU_INDENT_PX))
                .pr(px(TRAY_MENU_ROW_PX))
                .rounded_sm()
                .bg(if is_hovered {
                    crate::config::text_color_alpha(0x1a)
                } else {
                    rgba(0x00000000)
                })
                .text_color(if row.enabled {
                    crate::config::text_color()
                } else {
                    crate::config::text_color_alpha(0x66)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(row.label),
                )
                .when(has_children, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(crate::config::text_color_alpha(0x99))
                            .child(if row.is_expanded { "⌄" } else { "›" }),
                    )
                });

            if row.enabled {
                item_el = item_el
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered_id = Some(id);
                        } else if this.hovered_id == Some(id) {
                            this.hovered_id = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if has_children {
                                this.toggle_submenu(id, cx);
                            } else {
                                this.tray_service.menu_click(&menu_key, id);
                                this.start_close(window, cx);
                            }
                        }),
                    );
            }

            list = list.child(item_el);
        }

        let body = self
            .popup
            .panel_body("tray-menu-body", cx)
            .p(px(TRAY_MENU_PADDING))
            .text_sm()
            .child(list);

        self.popup.wrap_viewport("tray-menu", window, body)
    }
}
