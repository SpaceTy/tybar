use std::sync::Arc;

use gpui::{FontWeight, Window, WindowTextSystem};

use crate::launcher::AppEntry;
use crate::ui::clipboard_window::CLIPBOARD_PREVIEW_WIDTH;
use crate::ui::popup::{measure_text_width_with_system, PopupCorners};

pub const LAUNCHER_PANEL_WIDTH: f32 = 520.0;
pub const LAUNCHER_MIN_WIDTH: f32 = 220.0;
pub const LAUNCHER_PADDING: f32 = 16.0;
pub const LAUNCHER_SEARCH_HEIGHT: f32 = 40.0;
pub const LAUNCHER_GAP: f32 = 10.0;
pub const LAUNCHER_DIVIDER_HEIGHT: f32 = 1.0;
pub const LAUNCHER_ROW_HEIGHT: f32 = 44.0;
pub const LAUNCHER_EMPTY_HEIGHT: f32 = 56.0;
pub const LAUNCHER_MAX_VISIBLE_ROWS: usize = 8;

pub(super) const SEARCH_PLACEHOLDER: &str = "Search applications...";

pub fn launcher_visible_range(item_count: usize, selected_idx: usize) -> (usize, usize) {
    let visible_count = item_count.min(LAUNCHER_MAX_VISIBLE_ROWS);
    let scroll_start = if selected_idx >= LAUNCHER_MAX_VISIBLE_ROWS {
        (selected_idx + 1 - LAUNCHER_MAX_VISIBLE_ROWS).min(item_count.saturating_sub(visible_count))
    } else {
        0
    };
    (scroll_start, visible_count)
}

pub fn launcher_widget_width_with_system(
    results: &[Arc<AppEntry>],
    query: &str,
    selected_idx: usize,
    text_system: &WindowTextSystem,
) -> f32 {
    const SEARCH_CHROME: f32 = LAUNCHER_PADDING * 2.0 + 36.0;
    const ROW_CHROME: f32 = LAUNCHER_PADDING * 2.0 + 64.0;

    let search_label = if query.is_empty() { SEARCH_PLACEHOLDER } else { query };
    let search_w =
        measure_text_width_with_system(search_label, 13.0, FontWeight::NORMAL, text_system)
            + SEARCH_CHROME;

    let (scroll_start, visible_count) = launcher_visible_range(results.len(), selected_idx);
    let max_row = results
        .iter()
        .skip(scroll_start)
        .take(visible_count)
        .map(|app| {
            ROW_CHROME
                + measure_text_width_with_system(&app.name, 13.0, FontWeight::NORMAL, text_system)
        })
        .fold(LAUNCHER_MIN_WIDTH, f32::max);

    max_row
        .max(search_w)
        .clamp(LAUNCHER_MIN_WIDTH, LAUNCHER_PANEL_WIDTH)
        .ceil()
}

pub fn picker_width(
    apps: &[Arc<AppEntry>],
    query: &str,
    selected: usize,
    text: &WindowTextSystem,
    title: &str,
    multiple: bool,
    screencast: bool,
) -> f32 {
    let width = launcher_widget_width_with_system(apps, query, selected, text);
    let measure = |s: &str| measure_text_width_with_system(s, 13., FontWeight::NORMAL, text);
    let header = measure(if query.is_empty() { title } else { query })
        + LAUNCHER_PADDING * 2.
        + 36.
        + if multiple {
            measure(&format!("Share ({})", apps.len())) + 10.
        } else {
            0.
        };
    width.max(header.ceil()).min(LAUNCHER_PANEL_WIDTH)
        + if screencast && !apps.is_empty() {
            CLIPBOARD_PREVIEW_WIDTH
        } else {
            0.
        }
}

pub fn launcher_widget_width(
    results: &[Arc<AppEntry>],
    query: &str,
    selected_idx: usize,
    window: &Window,
) -> f32 {
    launcher_widget_width_with_system(results, query, selected_idx, window.text_system())
}

pub fn launcher_target_window_size(
    results: &[Arc<AppEntry>],
    query: &str,
    selected_idx: usize,
    corners: PopupCorners,
    window: &Window,
    cx: &gpui::App,
) -> (f32, f32) {
    let w = launcher_widget_width(results, query, selected_idx, window) + corners.extra_width();
    let h = launcher_widget_height(results.len(), crate::launcher_max_height(cx));
    (w, h)
}

pub fn launcher_widget_height(item_count: usize, max_height: f32) -> f32 {
    let visible = item_count.min(LAUNCHER_MAX_VISIBLE_ROWS);
    let list_height = if visible == 0 {
        LAUNCHER_EMPTY_HEIGHT
    } else {
        visible as f32 * LAUNCHER_ROW_HEIGHT
    };
    let base = LAUNCHER_PADDING * 2.0
        + LAUNCHER_SEARCH_HEIGHT
        + LAUNCHER_GAP
        + LAUNCHER_DIVIDER_HEIGHT
        + LAUNCHER_GAP;
    (base + list_height).min(max_height).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_height_fits_content_and_clamps_to_max() {
        let base = LAUNCHER_PADDING * 2.0
            + LAUNCHER_SEARCH_HEIGHT
            + LAUNCHER_GAP
            + LAUNCHER_DIVIDER_HEIGHT
            + LAUNCHER_GAP;
        assert_eq!(launcher_widget_height(0, 800.0), base + LAUNCHER_EMPTY_HEIGHT);
        assert_eq!(launcher_widget_height(1, 800.0), base + LAUNCHER_ROW_HEIGHT);
        assert_eq!(launcher_widget_height(4, 800.0), base + 4.0 * LAUNCHER_ROW_HEIGHT);
        assert_eq!(
            launcher_widget_height(LAUNCHER_MAX_VISIBLE_ROWS, 800.0),
            base + LAUNCHER_MAX_VISIBLE_ROWS as f32 * LAUNCHER_ROW_HEIGHT
        );
        assert_eq!(
            launcher_widget_height(20, 800.0),
            base + LAUNCHER_MAX_VISIBLE_ROWS as f32 * LAUNCHER_ROW_HEIGHT
        );
        assert_eq!(launcher_widget_height(20, 300.0), 300.0);
    }

    #[test]
    fn launcher_visible_range_tracks_scroll_window() {
        assert_eq!(launcher_visible_range(0, 0), (0, 0));
        assert_eq!(launcher_visible_range(5, 0), (0, 5));
        assert_eq!(launcher_visible_range(5, 4), (0, 5));
        assert_eq!(launcher_visible_range(12, 0), (0, 8));
        assert_eq!(launcher_visible_range(12, 7), (0, 8));
        assert_eq!(launcher_visible_range(12, 8), (1, 8));
        assert_eq!(launcher_visible_range(12, 11), (4, 8));
        assert_eq!(launcher_visible_range(12, 99), (4, 8));
    }
}
