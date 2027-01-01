use super::popup::{
    build_popup_window_options, right_aligned_placement, PopupCorners, PopupHorizontal,
    PopupLifecycle, PopupWindowSpec, ProgressAnimator, ResizeAnimator,
};
use crate::config::QuickfilesConfig;
use gpui::{prelude::*, *};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const PAD: f32 = 12.;
const HEADER: f32 = 34.;
const GAP: f32 = 8.;
const ROW: f32 = 30.;
const PLACE_GAP: f32 = 4.;
const RECENT_ROW: f32 = 42.;
const GROUP_HEADER: f32 = 22.;
const ROWS: usize = 6;
const ROW_PAD_X: f32 = 6.;
const ENTRY_GAP: f32 = 5.;
const ENTRY_ICON_WIDTH: f32 = 18.;
const PLACE_ICON_GAP: f32 = 6.;
const FONT: f32 = 13.;
const SUB_FONT: f32 = 11.;
const NEW_DOWNLOAD_HIGHLIGHT_DURATION: Duration = Duration::from_secs(4);
const SELECTION_ANIM_DURATION: Duration = Duration::from_millis(260);
const NEW_STAR_WIDTH: f32 = 16.;
const FOLDER_BUTTON_WIDTH: f32 = 20.;
const UNDERLINE_HEIGHT: f32 = 2.;

fn relative_time(date: SystemTime, now: SystemTime) -> String {
    let secs = now.duration_since(date).map(|d| d.as_secs()).unwrap_or(0);
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 604_800 {
        format!("{}d ago", secs / 86_400)
    } else if secs < 2_592_000 {
        format!("{}w ago", secs / 604_800)
    } else {
        format!("{}mo ago", secs / 2_592_000)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DateRange {
    ThisHour,
    ThisDay,
    ThisWeek,
    Earlier,
}

impl DateRange {
    fn from_time(date: SystemTime, now: SystemTime) -> Self {
        let secs = now.duration_since(date).map(|d| d.as_secs()).unwrap_or(0);
        if secs < 3600 {
            Self::ThisHour
        } else if secs < 86_400 {
            Self::ThisDay
        } else if secs < 604_800 {
            Self::ThisWeek
        } else {
            Self::Earlier
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::ThisHour => "This hour",
            Self::ThisDay => "This day",
            Self::ThisWeek => "This week",
            Self::Earlier => "Earlier",
        }
    }
}

fn file_icon_name(path: &Path, folder: bool) -> &'static str {
    if folder {
        return "folder";
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif") => {
            "image-x-generic"
        }
        Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "wmv") => "video-x-generic",
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus") => "audio-x-generic",
        Some("zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst") => "package-x-generic",
        Some("pdf") => "application-pdf",
        Some("doc" | "docx" | "odt" | "rtf") => "x-office-document",
        Some("txt" | "md" | "tex") => "text-x-generic",
        Some("xls" | "xlsx" | "ods" | "csv") => "x-office-spreadsheet",
        Some("ppt" | "pptx" | "odp") => "x-office-presentation",
        Some(
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
            | "sh" | "toml" | "yaml" | "yml" | "json" | "html" | "css" | "sql" | "lua" | "zig",
        ) => "text-x-script",
        Some("appimage" | "deb" | "rpm" | "pkg" | "iso" | "bin") => "application-x-executable",
        _ => "text-x-generic",
    }
}

fn resolve_file_icon(path: &Path, folder: bool) -> Option<PathBuf> {
    let name = file_icon_name(path, folder);
    crate::tray::resolve_icon_path(name, "").or_else(|| {
        if folder {
            None
        } else {
            crate::tray::resolve_icon_path("text-x-generic", "")
        }
    })
}

fn file_icon(path: &Path, folder: bool) -> (&'static str, u32) {
    if folder {
        return ("📁", crate::config::accent_rgb());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif") => {
            ("🖼", 0x94e2d5)
        }
        Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "wmv") => ("🎬", 0xf38ba8),
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus") => ("🎵", 0xcba6f7),
        Some("zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst") => ("📦", 0xfab387),
        Some("pdf") => ("📕", 0xf38ba8),
        Some("doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "tex") => ("📝", 0x89dceb),
        Some("xls" | "xlsx" | "ods" | "csv") => ("📊", 0xa6e3a1),
        Some("ppt" | "pptx" | "odp") => ("📽", 0xf9e2af),
        Some(
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
            | "sh" | "toml" | "yaml" | "yml" | "json" | "html" | "css" | "sql" | "lua" | "zig",
        ) => ("💻", 0xf9e2af),
        Some("appimage" | "deb" | "rpm" | "pkg" | "iso" | "bin") => ("⚙", 0xbac2de),
        _ => ("📄", 0xa6adc8),
    }
}

fn expand(path: &Path) -> PathBuf {
    match (path.strip_prefix("~"), std::env::home_dir()) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_owned(),
    }
}
pub fn downloads_directory(config: &QuickfilesConfig) -> PathBuf {
    expand(&config.downloads)
}
fn is_partial_download(name: &str) -> bool {
    name.ends_with(".part") || name.ends_with(".crdownload")
}
pub fn snapshot_downloads(dir: &Path) -> std::io::Result<HashSet<PathBuf>> {
    let mut files = HashSet::new();
    for item in std::fs::read_dir(dir)?.flatten() {
        let path = item.path();
        let name = label(&path);
        if name.starts_with('.')
            || is_partial_download(&name)
            || !item.file_type().map(|t| t.is_file()).unwrap_or(false)
        {
            continue;
        }
        files.insert(path);
    }
    Ok(files)
}
fn label(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn delete_word(s: &mut String) {
    while s.ends_with('/') || s.ends_with(char::is_whitespace) {
        s.pop();
    }
    while let Some(ch) = s.chars().next_back() {
        if ch == '/' || ch.is_whitespace() {
            break;
        }
        s.pop();
    }
}

fn preserve_filename(old_query: &str, new_dir: &str) -> String {
    if let Some(name) = old_query.rsplit('/').next() {
        if !name.is_empty() && !old_query.ends_with('/') {
            return format!("{new_dir}{name}");
        }
    }
    new_dir.to_string()
}

fn directory(p: &Path) -> String {
    format!("{}/", p.display().to_string().trim_end_matches('/'))
}

fn fuzzy_score(name: &str, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let name_chars: Vec<char> = name.chars().collect();
    let query_chars: Vec<char> = query.chars().collect();
    let mut qi = 0;
    let mut score = 0i32;
    let mut prev_match: Option<usize> = None;

    for (ni, &nc) in name_chars.iter().enumerate() {
        if qi == query_chars.len() {
            break;
        }
        let qc = query_chars[qi];
        if nc.to_ascii_lowercase() == qc.to_ascii_lowercase() {
            score += 10;
            if nc == qc {
                score += 2;
            }
            if ni == 0 {
                score += 15;
            } else if matches!(name_chars[ni - 1], '/' | '_' | '-' | '.' | ' ') {
                score += 12;
            }
            if ni > 0 && prev_match == Some(ni - 1) {
                score += 14;
            }
            prev_match = Some(ni);
            qi += 1;
        }
    }

    if qi == query_chars.len() {
        // Prefer shorter names when scores tie.
        Some(score - name_chars.len() as i32)
    } else {
        None
    }
}

struct DraggedFile {
    path: PathBuf,
    folder: bool,
    name: String,
    icon: &'static str,
    icon_path: Option<PathBuf>,
}

impl Render for DraggedFile {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let icon_el = if let Some(path) = self.icon_path.clone() {
            img(path)
                .w(px(16.))
                .h(px(16.))
                .flex_none()
                .into_any_element()
        } else {
            div().child(self.icon).into_any_element()
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded_md()
            .bg(rgb(0x1e1e26))
            .border_1()
            .border_color(rgb(0x45475a))
            .text_color(crate::config::text_color())
            .text_size(px(FONT))
            .child(icon_el)
            .child(self.name.clone())
    }
}

struct Entry {
    path: PathBuf,
    folder: bool,
    downloading: bool,
    date: SystemTime,
    score: i32,
}
fn scan(query: &str, browse: bool) -> std::io::Result<Vec<Entry>> {
    let (parent, prefix) = query.rsplit_once('/').unwrap_or(("~", query));
    let dir = if parent.is_empty() {
        PathBuf::from("/")
    } else {
        expand(Path::new(parent))
    };
    let mut entries = vec![];
    for item in std::fs::read_dir(dir)?.flatten() {
        let path = item.path();
        let name = label(&path);
        if name.starts_with('.') && !prefix.starts_with('.') {
            continue;
        }
        let Some(score) = (if browse {
            fuzzy_score(&name, prefix)
        } else {
            Some(0)
        }) else {
            continue;
        };
        let Ok(meta) = path.metadata() else { continue };
        if !browse && meta.is_dir() {
            continue;
        }
        entries.push(Entry {
            path,
            folder: meta.is_dir(),
            downloading: !browse && is_partial_download(&name),
            date: meta
                .created()
                .or_else(|_| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH),
            score,
        });
    }
    if browse {
        if prefix.is_empty() {
            entries.sort_by_cached_key(|e| (!e.folder, label(&e.path).to_lowercase()));
        } else {
            entries.sort_by_cached_key(|e| {
                (
                    std::cmp::Reverse(e.score),
                    !e.folder,
                    label(&e.path).to_lowercase(),
                )
            });
        }
    } else {
        entries.sort_by_key(|e| std::cmp::Reverse(e.date));
        entries.truncate(ROWS)
    }
    Ok(entries)
}

pub struct Listing {
    places: Vec<(String, PathBuf, Option<PathBuf>)>,
    query: String,
    browse: bool,
    entries: Vec<Entry>,
    message: String,
    sidebar: f32,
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
    pub fn initial_portal(config: QuickfilesConfig, path: Option<PathBuf>, save: bool) -> Self {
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
        let _ = save;
        list
    }
    fn set(&mut self, result: std::io::Result<Vec<Entry>>) {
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
        let mut last = None;
        let mut count = 0;
        for e in &self.entries {
            let group = DateRange::from_time(e.date, now);
            if last != Some(group) {
                count += 1;
                last = Some(group);
            }
        }
        count
    }
    fn height(&self) -> f32 {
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
            let content_h = places_h.max(ROW * rows as f32);
            PAD * 2. + HEADER + GAP + content_h
        } else {
            let rows = self.entries.len().max(1);
            let groups = self.group_header_count();
            let row_h = if self.entries.is_empty() {
                ROW
            } else {
                RECENT_ROW
            };
            PAD * 2. + row_h * rows as f32 + GROUP_HEADER * groups as f32
        }
    }
    pub fn portal_options(&mut self, distance: f32, cx: &App) -> (WindowOptions, PopupCorners) {
        self.sidebar = if self.browse && !self.places.is_empty() {
            110.
        } else {
            0.
        };
        let width = (super::launcher_window::LAUNCHER_PANEL_WIDTH * 2. / 3.).ceil();
        let (margin, corners) = right_aligned_placement(distance, width);
        (
            build_popup_window_options(
                cx,
                PopupWindowSpec {
                    namespace: "quickfiles-widget",
                    app_id: "com.tybar.quickfiles",
                    content_width: width,
                    height: self.height(),
                    corners,
                    horizontal: PopupHorizontal::Right { margin },
                    layer: gpui::layer_shell::Layer::Top,
                    is_resizable: false,
                },
            ),
            corners,
        )
    }
    fn layout_width(&mut self, window: &Window) -> f32 {
        let measure =
            |s: &str| crate::measure_text_width(s, FONT, FontWeight::NORMAL, window).ceil();
        let measure_sub =
            |s: &str| crate::measure_text_width(s, SUB_FONT, FontWeight::NORMAL, window).ceil();
        self.sidebar = if self.browse && !self.places.is_empty() {
            self.places
                .iter()
                .map(|(s, _, icon)| {
                    measure(s)
                        + if icon.is_some() {
                            16. + PLACE_ICON_GAP
                        } else {
                            0.
                        }
                        + 2. * ROW_PAD_X
                })
                .fold(0., f32::max)
                .min(150.)
        } else {
            0.
        };
        let min_width = if self.browse {
            let base = (super::launcher_window::LAUNCHER_PANEL_WIDTH * 2. / 3.).ceil();
            let query_w = measure(&self.query) + 2. * PAD + 28.;
            base.max(query_w)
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
                let sidebar_w = if self.sidebar > 0. {
                    self.sidebar + GAP
                } else {
                    0.
                };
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
                PopupWindowSpec {
                    namespace: "quickfiles-widget",
                    app_id: "com.tybar.quickfiles",
                    content_width: width,
                    height: self.height(),
                    corners,
                    horizontal: PopupHorizontal::Right { margin },
                    layer: gpui::layer_shell::Layer::Top,
                    is_resizable: false,
                },
            ),
            corners,
        )
    }
}

pub struct Quickfiles {
    pub browse: bool,
    list: Listing,
    selected: usize,
    selected_place: usize,
    focus: FocusHandle,
    popup: PopupLifecycle,
    _activation: Subscription,
    read: Option<Task<()>>,
    scroll: ScrollHandle,
    cursor_visible: bool,
    last_typed: Instant,
    cursor: usize,
    selection_anchor: Option<usize>,
    new_downloads: HashSet<PathBuf>,
    highlight_until: Option<Instant>,
    selection_from: Option<usize>,
    selection_anim: ProgressAnimator,
    cached_target_size: Option<(f32, f32)>,
    resize_anim: ResizeAnimator,
    pick_tx: Option<tokio::sync::oneshot::Sender<Option<PathBuf>>>,
    save: bool,
    confirm_overwrite: Option<PathBuf>,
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
        let highlight_until = if !list.browse && !new_downloads.is_empty() {
            Some(Instant::now() + NEW_DOWNLOAD_HIGHLIGHT_DURATION)
        } else {
            None
        };
        let requires_input = pick_tx.is_some();
        let initial_cursor = list.query.len();
        let this = Self {
            browse: list.browse,
            list,
            selected: 0,
            selected_place: 0,
            focus,
            popup: PopupLifecycle::new(window, corners).with_close_on_unfocus(!requires_input),
            _activation: PopupLifecycle::observe_activation(window, cx, |w| &mut w.popup),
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
    fn reset_selection_animation(&mut self) {
        self.selection_from = None;
        self.selection_anim = ProgressAnimator::new(1.0);
    }
    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index == self.selected {
            return;
        }
        self.selection_from = Some(self.selected);
        self.selected = index;
        self.selection_anim = ProgressAnimator::new(0.0);
        self.selection_anim
            .animate_to(1.0, SELECTION_ANIM_DURATION, true, window, cx);
    }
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
            let ch = s[p..i].chars().next().unwrap_or(' ');
            if !is_sep(ch) {
                break;
            }
            i = p;
        }
        while i > 0 {
            let p = Self::prev_char_boundary(s, i);
            let ch = s[p..i].chars().next().unwrap_or(' ');
            if is_sep(ch) {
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
        let c = self.cursor;
        if a == c {
            None
        } else {
            Some((a.min(c), a.max(c)))
        }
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

    fn refresh(&mut self, cx: &mut Context<Self>) {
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
    fn choose(
        &mut self,
        i: usize,
        complete: bool,
        use_default_app: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.list.entries.get(i) else {
            return;
        };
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
    fn save_path(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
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
            "k" if k.modifiers.control && k.modifiers.shift && self.browse => {
                if !self.list.places.is_empty() {
                    self.selected_place = self.selected_place.saturating_sub(1);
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
            "j" if k.modifiers.control && k.modifiers.shift && self.browse => {
                if !self.list.places.is_empty() {
                    let max = self.list.places.len().saturating_sub(1);
                    self.selected_place = (self.selected_place + 1).min(max);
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
            "k" if k.modifiers.control => {
                self.select(self.selected.saturating_sub(1), w, cx);
                self.scroll.scroll_to_item(self.selected);
                cx.notify();
                return;
            }
            "j" if k.modifiers.control => {
                let max = self.list.entries.len().saturating_sub(1);
                self.select((self.selected + 1).min(max), w, cx);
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
                let text = if let Some((start, end)) = self.selection_range() {
                    self.list.query[start..end].to_string()
                } else {
                    self.list.query.clone()
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                return;
            }
            "x" if k.modifiers.control => {
                self.clamp_cursor();
                if let Some((start, end)) = self.selection_range() {
                    let text = self.list.query[start..end].to_string();
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    self.delete_selection();
                } else {
                    return;
                }
            }
            "left" => {
                self.clamp_cursor();
                let next = if !k.modifiers.shift {
                    if let Some((start, _)) = self.selection_range() {
                        start
                    } else if k.modifiers.control {
                        Self::prev_word_boundary(&self.list.query, self.cursor)
                    } else {
                        Self::prev_char_boundary(&self.list.query, self.cursor)
                    }
                } else if k.modifiers.control {
                    Self::prev_word_boundary(&self.list.query, self.cursor)
                } else {
                    Self::prev_char_boundary(&self.list.query, self.cursor)
                };
                self.move_cursor(next, k.modifiers.shift);
                cx.notify();
                return;
            }
            "right" => {
                self.clamp_cursor();
                let next = if !k.modifiers.shift {
                    if let Some((_, end)) = self.selection_range() {
                        end
                    } else if k.modifiers.control {
                        Self::next_word_boundary(&self.list.query, self.cursor)
                    } else {
                        Self::next_char_boundary(&self.list.query, self.cursor)
                    }
                } else if k.modifiers.control {
                    Self::next_word_boundary(&self.list.query, self.cursor)
                } else {
                    Self::next_char_boundary(&self.list.query, self.cursor)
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
fn row() -> Div {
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
        .hover(|d| d.bg(rgb(0x303039)))
}
fn selection_underline_fraction(
    index: usize,
    selected: usize,
    from: Option<usize>,
    progress: f32,
) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    if index == selected {
        if from.is_some() {
            progress
        } else {
            1.0
        }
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
                        rgb(0x313244)
                    })
                    .when(active, |d| d.bg(rgb(0x202735)))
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
                        s.refresh(cx)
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
        let mut files = div()
            .id("files")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if l.entries.is_empty() {
            files = files.child(div().p_2().child(l.message.clone()))
        }
        let now = SystemTime::now();
        let highlight_active = self
            .highlight_until
            .is_some_and(|until| Instant::now() < until);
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
                            .text_color(rgb(0x888894))
                            .child(group.label()),
                    );
                }
            }
            let (icon, icon_color) = file_icon(&e.path, e.folder);
            let icon_path = resolve_file_icon(&e.path, e.folder);
            let icon_el = if let Some(path) = icon_path.clone() {
                img(path)
                    .w(px(16.))
                    .h(px(16.))
                    .flex_none()
                    .into_any_element()
            } else {
                div()
                    .w(px(ENTRY_ICON_WIDTH))
                    .flex()
                    .justify_center()
                    .flex_none()
                    .text_color(rgb(icon_color))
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
                            .text_color(rgb(0x888894))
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
            let downloading_indicator: Option<gpui::AnyElement> = e.downloading.then(|| {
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
                            let drop = wave * 2.5;
                            let opacity = 0.55 + 0.45 * (0.5 + 0.5 * wave);
                            el.top(px(drop)).opacity(opacity)
                        },
                    ))
                    .into_any_element()
            });
            let new_star: Option<gpui::AnyElement> = (!e.downloading && is_new_download).then(|| {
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
            let folder_button: Option<gpui::AnyElement> = (!self.browse).then(|| {
                div()
                    .id(("open-folder", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(FOLDER_BUTTON_WIDTH))
                    .h(px(FOLDER_BUTTON_WIDTH))
                    .flex_none()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(crate::config::accent_color())
                    .hover(|d| d.bg(crate::config::text_color_alpha(0x1a)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        let open_path = open_folder_path.clone();
                        cx.background_executor()
                            .spawn(async move {
                                let dir = open_path
                                    .parent()
                                    .map(Path::to_path_buf)
                                    .unwrap_or(open_path);
                                let _ = std::process::Command::new("xdg-open")
                                    .arg(dir)
                                    .status();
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
        let header = div()
            .id("path-bar")
            .flex()
            .items_center()
            .h(px(HEADER))
            .px(px(10.))
            .rounded_lg()
            .bg(rgb(0x1b1b20))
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
                        let cur = if q.is_char_boundary(cur) {
                            cur
                        } else {
                            q.len()
                        };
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
                            if cur == start {
                                line = line.child(cursor_bar).child(after);
                            } else {
                                line = line.child(after).child(cursor_bar);
                            }
                        } else {
                            let before = q[..cur].to_string();
                            let after = q[cur..].to_string();
                            line = line.child(before).child(cursor_bar).child(after);
                        }
                        line.into_any_element()
                    } else {
                        div().into_any_element()
                    }),
            );
        let panel = self.popup.corners.apply_bottom_rounding(
            div()
                .id("quickfiles")
                .track_focus(&self.focus)
                .size_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .p(px(PAD))
                .gap(px(GAP))
                .bg(crate::config::theme_color())
                .text_color(crate::config::text_color())
                .text_size(px(FONT))
                .on_key_down(cx.listener(Self::key)),
        );
        let body = PopupLifecycle::attach_swipe_handlers(panel, cx, |s| &mut s.popup)
            .when(self.browse, |d| d.child(header))
            .child(
                div()
                    .flex()
                    .gap(px(GAP))
                    .flex_1()
                    .min_h_0()
                    .when(l.sidebar > 0., |d| d.child(places))
                    .child(files),
            );
        self.popup.wrap_panel(
            "quickfiles-widget",
            window.viewport_size().height.as_f32(),
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        directory, file_icon, label, relative_time, scan, selection_underline_fraction,
        snapshot_downloads, DateRange,
    };
    use std::path::Path;
    use std::time::{Duration, SystemTime};
    #[test]
    fn completion_and_recent_files() {
        let dir = std::env::temp_dir().join(format!("tybar-quickfiles-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("Example")).unwrap();
        for name in [
            "Extra",
            "other",
            ".hidden",
            "pending.part",
            "pending.crdownload",
        ] {
            std::fs::write(dir.join(name), []).unwrap();
        }
        let query = directory(&dir);
        let matches = scan(&format!("{query}Ex"), true).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(label(&matches[0].path), "Extra");
        assert!(matches[1].folder);
        let recent = scan(&query, false).unwrap();
        assert_eq!(recent.len(), 4);
        assert!(recent[0].date >= recent[1].date);
        assert_eq!(recent.iter().filter(|e| e.downloading).count(), 2);
        assert_eq!(scan(&format!("{query}."), true).unwrap().len(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selection_underline_expands_before_old_line_shrinks() {
        let none = None;
        assert_eq!(selection_underline_fraction(0, 0, none, 1.0), 1.0);
        assert_eq!(selection_underline_fraction(1, 0, none, 1.0), 0.0);
        let moving = Some(0);
        assert_eq!(selection_underline_fraction(1, 1, moving, 0.0), 0.0);
        assert_eq!(selection_underline_fraction(0, 1, moving, 0.25), 1.0);
        assert_eq!(selection_underline_fraction(1, 1, moving, 0.5), 0.5);
        assert_eq!(selection_underline_fraction(0, 1, moving, 0.5), 1.0);
        assert_eq!(selection_underline_fraction(1, 1, moving, 0.75), 0.75);
        assert_eq!(selection_underline_fraction(0, 1, moving, 0.75), 0.5);
        assert_eq!(selection_underline_fraction(1, 1, moving, 1.0), 1.0);
        assert_eq!(selection_underline_fraction(0, 1, moving, 1.0), 0.0);
    }

    #[test]
    fn download_snapshot_ignores_partial_and_hidden_files() {
        let dir =
            std::env::temp_dir().join(format!("tybar-download-snapshot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["ready.zip", ".hidden", "partial.part", "browser.crdownload"] {
            std::fs::write(dir.join(name), []).unwrap();
        }
        let snapshot = snapshot_downloads(&dir).unwrap();
        assert_eq!(snapshot.len(), 1);
        assert!(snapshot.contains(&dir.join("ready.zip")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn date_ranges_and_icons() {
        let now = SystemTime::now();
        assert_eq!(
            DateRange::from_time(now - Duration::from_secs(600), now),
            DateRange::ThisHour
        );
        assert_eq!(
            DateRange::from_time(now - Duration::from_secs(7200), now),
            DateRange::ThisDay
        );
        assert_eq!(
            DateRange::from_time(now - Duration::from_secs(3 * 86_400), now),
            DateRange::ThisWeek
        );
        assert_eq!(
            DateRange::from_time(now - Duration::from_secs(10 * 86_400), now),
            DateRange::Earlier
        );
        assert_eq!(file_icon(Path::new("dir"), true).0, "📁");
        assert_eq!(file_icon(Path::new("photo.png"), false).0, "🖼");
        assert_eq!(file_icon(Path::new("clip.mp4"), false).0, "🎬");
        assert_eq!(file_icon(Path::new("track.mp3"), false).0, "🎵");
        assert_eq!(file_icon(Path::new("archive.zip"), false).0, "📦");
        assert_eq!(file_icon(Path::new("doc.pdf"), false).0, "📕");
        assert_eq!(file_icon(Path::new("main.rs"), false).0, "💻");
        assert_eq!(file_icon(Path::new("unknown.xyz"), false).0, "📄");
        assert_eq!(
            relative_time(now - Duration::from_secs(10), now),
            "just now"
        );
        assert_eq!(relative_time(now - Duration::from_secs(300), now), "5m ago");
        assert_eq!(
            relative_time(now - Duration::from_secs(7200), now),
            "2h ago"
        );
        assert_eq!(
            relative_time(now - Duration::from_secs(3 * 86_400), now),
            "3d ago"
        );
    }
}
