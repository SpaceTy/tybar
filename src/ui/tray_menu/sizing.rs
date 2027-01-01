use std::collections::HashSet;

use gpui::layer_shell::Layer;
use gpui::{App, FontWeight, Window, WindowOptions, WindowTextSystem};

use crate::tray::{TrayMenu, TrayMenuItem};
use crate::ui::popup::{
    build_popup_window_options, display_max_height, measure_text_width_with_system,
    right_aligned_placement, PopupCorners, PopupWindowSpec,
};

pub const TRAY_MENU_PADDING: f32 = 8.0;
pub const TRAY_MENU_ROW_HEIGHT: f32 = 30.0;
pub const TRAY_MENU_SEP_HEIGHT: f32 = 9.0;
pub const TRAY_MENU_GAP: f32 = 2.0;
pub const TRAY_MENU_EMPTY_HEIGHT: f32 = 36.0;
pub const TRAY_MENU_ROW_PX: f32 = 12.0;
pub const TRAY_MENU_INDENT_PX: f32 = 14.0;
const TRAY_MENU_CHEVRON_W: f32 = 18.0;
const TRAY_MENU_MIN_WIDTH: f32 = 140.0;
const TRAY_MENU_MAX_WIDTH: f32 = 380.0;
const TRAY_MENU_FONT_SIZE: f32 = 14.0;

#[derive(Debug, Clone)]
pub(crate) struct VisibleRow {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub is_separator: bool,
    pub has_children: bool,
    pub is_expanded: bool,
    pub depth: usize,
}

fn format_row_label(item: &TrayMenuItem) -> String {
    let prefix = match item.checked {
        Some(true) => "✓ ",
        Some(false) => "   ",
        None => "",
    };
    format!("{prefix}{}", item.label)
}

pub(crate) fn collect_visible_rows(
    items: &[TrayMenuItem],
    expanded: &HashSet<i32>,
    depth: usize,
    out: &mut Vec<VisibleRow>,
) {
    for item in items {
        let has_children = !item.children.is_empty();
        let is_expanded = has_children && expanded.contains(&item.id);
        out.push(VisibleRow {
            id: item.id,
            label: format_row_label(item),
            enabled: item.enabled,
            is_separator: item.is_separator,
            has_children,
            is_expanded,
            depth,
        });
        if is_expanded {
            collect_visible_rows(&item.children, expanded, depth + 1, out);
        }
    }
}

pub fn tray_menu_height(
    items: &[TrayMenuItem],
    expanded: &HashSet<i32>,
    max_height: f32,
) -> f32 {
    let mut rows = Vec::new();
    collect_visible_rows(items, expanded, 0, &mut rows);
    if rows.is_empty() {
        return (TRAY_MENU_PADDING * 2.0 + TRAY_MENU_EMPTY_HEIGHT)
            .min(max_height)
            .round();
    }
    let items_h: f32 = rows
        .iter()
        .map(|row| {
            if row.is_separator {
                TRAY_MENU_SEP_HEIGHT
            } else {
                TRAY_MENU_ROW_HEIGHT
            }
        })
        .sum();
    let gaps_h = rows.len().saturating_sub(1) as f32 * TRAY_MENU_GAP;
    (TRAY_MENU_PADDING * 2.0 + items_h + gaps_h)
        .min(max_height)
        .round()
}

pub fn tray_menu_width_with_system(
    items: &[TrayMenuItem],
    expanded: &HashSet<i32>,
    text_system: &WindowTextSystem,
) -> f32 {
    let mut rows = Vec::new();
    collect_visible_rows(items, expanded, 0, &mut rows);
    let max_row = rows
        .iter()
        .filter(|row| !row.is_separator)
        .map(|row| {
            let text_w = measure_text_width_with_system(
                &row.label,
                TRAY_MENU_FONT_SIZE,
                FontWeight::NORMAL,
                text_system,
            );
            let indent = row.depth as f32 * TRAY_MENU_INDENT_PX;
            let chevron = if row.has_children {
                TRAY_MENU_CHEVRON_W
            } else {
                0.0
            };
            TRAY_MENU_PADDING * 2.0 + TRAY_MENU_ROW_PX * 2.0 + indent + text_w + chevron + 6.0
        })
        .fold(TRAY_MENU_MIN_WIDTH, f32::max);
    max_row.clamp(TRAY_MENU_MIN_WIDTH, TRAY_MENU_MAX_WIDTH).ceil()
}

pub fn tray_menu_width(
    items: &[TrayMenuItem],
    expanded: &HashSet<i32>,
    window: &Window,
) -> f32 {
    tray_menu_width_with_system(items, expanded, window.text_system())
}

pub fn build_tray_menu_window_options(
    cx: &App,
    menu: &TrayMenu,
    bar_width: f32,
) -> (WindowOptions, PopupCorners, f32) {
    let max_height = display_max_height(cx, 64.0, 160.0, 480.0);
    let expanded = HashSet::new();
    let text_system = WindowTextSystem::new(cx.text_system().clone());
    let content_width = tray_menu_width_with_system(&menu.items, &expanded, &text_system);
    let height = tray_menu_height(&menu.items, &expanded, max_height);
    let (right_margin, corners) =
        right_aligned_placement((bar_width - menu.x).max(0.0), content_width);
    let options = build_popup_window_options(
        cx,
        PopupWindowSpec::right(
            "tybar-tray-menu",
            "tybar-tray-menu",
            content_width,
            height,
            corners,
            right_margin,
        )
        .layer(Layer::Overlay)
        .resizable(true),
    );
    (options, corners, max_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i32, label: &str, children: Vec<TrayMenuItem>) -> TrayMenuItem {
        TrayMenuItem {
            id,
            label: label.to_string(),
            enabled: true,
            is_separator: false,
            checked: None,
            children,
        }
    }

    fn sep(id: i32) -> TrayMenuItem {
        TrayMenuItem {
            id,
            label: String::new(),
            enabled: false,
            is_separator: true,
            checked: None,
            children: Vec::new(),
        }
    }

    #[test]
    fn tray_menu_height_fits_rows_separators_and_expanded_submenus() {
        let items = vec![
            item(1, "Open", vec![]),
            sep(2),
            item(3, "Profiles", vec![item(4, "Work", vec![]), item(5, "Home", vec![])]),
        ];
        let mut expanded = HashSet::new();
        let collapsed_h = TRAY_MENU_PADDING * 2.0
            + TRAY_MENU_ROW_HEIGHT * 2.0
            + TRAY_MENU_SEP_HEIGHT
            + TRAY_MENU_GAP * 2.0;
        assert_eq!(tray_menu_height(&items, &expanded, 480.0), collapsed_h.round());

        expanded.insert(3);
        let expanded_h = TRAY_MENU_PADDING * 2.0
            + TRAY_MENU_ROW_HEIGHT * 4.0
            + TRAY_MENU_SEP_HEIGHT
            + TRAY_MENU_GAP * 4.0;
        assert_eq!(tray_menu_height(&items, &expanded, 480.0), expanded_h.round());
        assert_eq!(tray_menu_height(&items, &expanded, 100.0), 100.0);
    }
}
