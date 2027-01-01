use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui::{App, FontWeight, Window, WindowOptions};

use crate::config::QuickfilesConfig;
use crate::ui::launcher_window::LAUNCHER_PANEL_WIDTH;
use crate::ui::popup::{
    build_popup_window_options, measure_text_width, right_aligned_placement, PopupCorners,
    PopupWindowSpec,
};

use super::files::{
    directory, downloads_directory, expand, label, relative_time, scan, DateRange, Entry,
    ENTRY_GAP, ENTRY_ICON_WIDTH, FOLDER_BUTTON_WIDTH, FONT, GAP, GROUP_HEADER, HEADER,
    NEW_STAR_WIDTH, PAD, PLACE_GAP, PLACE_ICON_GAP, RECENT_ROW, ROW, ROWS, ROW_PAD_X, SUB_FONT,
};

pub struct Listing {
    pub(super) places: Vec<(String, PathBuf, Option<PathBuf>)>,
    pub(super) query: String,
    pub(super) browse: bool,
    pub(super) entries: Vec<Entry>,
    pub(super) message: String,
    pub(super) sidebar: f32,
}

impl Listing {
    pub fn initial(config: QuickfilesConfig, browse: bool) -> Self {
        let query = directory(&downloads_directory(&config));
        let places = config
            .places
            .into_iter()
            .map(|place| {
                let p = place.path();
                let title = if let Some(custom) = place.name() {
                    custom.to_string()
                } else if p == Path::new("~") {
                    "Home".into()
                } else {
                    label(p)
                };
                let icon_path = place
                    .icon()
                    .and_then(|name| crate::tray::resolve_icon_path(name, ""));
                (title, expand(p), icon_path)
            })
            .collect();
        let mut list = Self {
            places,
            query,
            browse,
            entries: vec![],
            message: String::new(),
            sidebar: 0.,
        };
        list.set(scan(&list.query, browse));
        list
    }

    pub fn initial_portal(config: QuickfilesConfig, path: Option<PathBuf>, _save: bool) -> Self {
        let mut list = Self::initial(config, true);
        if let Some(path) = path {
            let path = if path.is_relative() {
                PathBuf::from(&list.query).join(path)
            } else {
                path
            };
            list.query = if path.is_dir() {
                directory(&path)
            } else {
                path.to_string_lossy().into_owned()
            };
            list.set(scan(&list.query, true));
        }
        list
    }

    pub(super) fn set(&mut self, result: std::io::Result<Vec<Entry>>) {
        self.message = match result {
            Ok(rows) => {
                self.entries = rows;
                if self.browse { "" } else { "No downloads" }.into()
            }
            Err(e) => {
                self.entries.clear();
                e.to_string()
            }
        };
    }

    fn group_header_count(&self) -> usize {
        if self.browse || self.entries.is_empty() {
            return 0;
        }
        let now = SystemTime::now();
        let (mut last, mut count) = (None, 0);
        for e in &self.entries {
            let group = DateRange::from_time(e.date, now);
            if last != Some(group) {
                count += 1;
                last = Some(group);
            }
        }
        count
    }

    pub(super) fn height(&self) -> f32 {
        if self.browse {
            let places_h = if self.places.is_empty() {
                0.
            } else {
                ROW * self.places.len() as f32
                    + PLACE_GAP * self.places.len().saturating_sub(1) as f32
            };
            let rows = if self.entries.is_empty() {
                1
            } else {
                self.entries.len().min(ROWS)
            };
            PAD * 2. + HEADER + GAP + places_h.max(ROW * rows as f32)
        } else {
            let rows = self.entries.len().max(1);
            let groups = self.group_header_count();
            let row_h = if self.entries.is_empty() { ROW } else { RECENT_ROW };
            PAD * 2. + row_h * rows as f32 + GROUP_HEADER * groups as f32
        }
    }

    pub fn portal_options(&mut self, distance: f32, cx: &App) -> (WindowOptions, PopupCorners) {
        self.sidebar = if self.browse && !self.places.is_empty() { 110. } else { 0. };
        let width = (LAUNCHER_PANEL_WIDTH * 2. / 3.).ceil();
        let (margin, corners) = right_aligned_placement(distance, width);
        (
            build_popup_window_options(
                cx,
                PopupWindowSpec::right(
                    "quickfiles-widget",
                    "com.tybar.quickfiles",
                    width,
                    self.height(),
                    corners,
                    margin,
                ),
            ),
            corners,
        )
    }

    pub(super) fn layout_width(&mut self, window: &Window) -> f32 {
        let measure = |s: &str| measure_text_width(s, FONT, FontWeight::NORMAL, window).ceil();
        let measure_sub =
            |s: &str| measure_text_width(s, SUB_FONT, FontWeight::NORMAL, window).ceil();
        self.sidebar = if self.browse && !self.places.is_empty() {
            self.places
                .iter()
                .map(|(s, _, icon)| {
                    measure(s)
                        + if icon.is_some() { 16. + PLACE_ICON_GAP } else { 0. }
                        + 2. * ROW_PAD_X
                })
                .fold(0., f32::max)
                .min(150.)
        } else {
            0.
        };
        let min_width = if self.browse {
            let base = (LAUNCHER_PANEL_WIDTH * 2. / 3.).ceil();
            base.max(measure(&self.query) + 2. * PAD + 28.)
        } else {
            measure(&self.message) + 2. * PAD + 16.
        };
        let now = SystemTime::now();
        self.entries
            .iter()
            .take(ROWS)
            .map(|e| {
                let name_w = measure(&label(&e.path));
                let text_w = if self.browse {
                    name_w
                } else {
                    name_w.max(measure_sub(&relative_time(e.date, now)))
                };
                let sidebar_w = if self.sidebar > 0. { self.sidebar + GAP } else { 0. };
                text_w
                    + sidebar_w
                    + ENTRY_ICON_WIDTH
                    + ENTRY_GAP
                    + if self.browse {
                        0.
                    } else {
                        ENTRY_GAP + NEW_STAR_WIDTH + ENTRY_GAP + FOLDER_BUTTON_WIDTH
                    }
                    + 2. * ROW_PAD_X
                    + 2. * PAD
            })
            .fold(min_width, f32::max)
            .min(640.)
    }

    pub fn options(
        &mut self,
        distance: f32,
        window: &Window,
        cx: &App,
    ) -> (WindowOptions, PopupCorners) {
        let width = self.layout_width(window);
        let (margin, corners) = right_aligned_placement(distance, width);
        (
            build_popup_window_options(
                cx,
                PopupWindowSpec::right(
                    "quickfiles-widget",
                    "com.tybar.quickfiles",
                    width,
                    self.height(),
                    corners,
                    margin,
                ),
            ),
            corners,
        )
    }
}
