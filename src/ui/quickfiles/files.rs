use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::config::QuickfilesConfig;

pub(super) const PAD: f32 = 12.;
pub(super) const HEADER: f32 = 34.;
pub(super) const GAP: f32 = 8.;
pub(super) const ROW: f32 = 30.;
pub(super) const PLACE_GAP: f32 = 4.;
pub(super) const RECENT_ROW: f32 = 42.;
pub(super) const GROUP_HEADER: f32 = 22.;
pub(super) const ROWS: usize = 6;
pub(super) const ROW_PAD_X: f32 = 6.;
pub(super) const ENTRY_GAP: f32 = 5.;
pub(super) const ENTRY_ICON_WIDTH: f32 = 18.;
pub(super) const PLACE_ICON_GAP: f32 = 6.;
pub(super) const FONT: f32 = 13.;
pub(super) const SUB_FONT: f32 = 11.;
pub(super) const NEW_DOWNLOAD_HIGHLIGHT_DURATION: Duration = Duration::from_secs(4);
pub(super) const SELECTION_ANIM_DURATION: Duration = Duration::from_millis(260);
pub(super) const NEW_STAR_WIDTH: f32 = 16.;
pub(super) const FOLDER_BUTTON_WIDTH: f32 = 20.;
pub(super) const UNDERLINE_HEIGHT: f32 = 2.;

pub(super) fn relative_time(date: SystemTime, now: SystemTime) -> String {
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
pub(super) enum DateRange {
    ThisHour,
    ThisDay,
    ThisWeek,
    Earlier,
}

impl DateRange {
    pub(super) fn from_time(date: SystemTime, now: SystemTime) -> Self {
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

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::ThisHour => "This hour",
            Self::ThisDay => "This day",
            Self::ThisWeek => "This week",
            Self::Earlier => "Earlier",
        }
    }
}

pub(super) fn expand(path: &Path) -> PathBuf {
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

pub(super) fn label(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(super) fn preserve_filename(old_query: &str, new_dir: &str) -> String {
    if let Some(name) = old_query.rsplit('/').next() {
        if !name.is_empty() && !old_query.ends_with('/') {
            return format!("{new_dir}{name}");
        }
    }
    new_dir.to_string()
}

pub(super) fn directory(p: &Path) -> String {
    format!("{}/", p.display().to_string().trim_end_matches('/'))
}

fn fuzzy_score(name: &str, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let name_chars: Vec<char> = name.chars().collect();
    let query_chars: Vec<char> = query.chars().collect();
    let (mut qi, mut score, mut prev_match) = (0, 0i32, None::<usize>);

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

    (qi == query_chars.len()).then_some(score - name_chars.len() as i32)
}

pub(super) struct Entry {
    pub path: PathBuf,
    pub folder: bool,
    pub downloading: bool,
    pub date: SystemTime,
    pub score: i32,
}

pub(super) fn scan(query: &str, browse: bool) -> std::io::Result<Vec<Entry>> {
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
        let Some(score) = (if browse { fuzzy_score(&name, prefix) } else { Some(0) }) else {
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
                (std::cmp::Reverse(e.score), !e.folder, label(&e.path).to_lowercase())
            });
        }
    } else {
        entries.sort_by_key(|e| std::cmp::Reverse(e.date));
        entries.truncate(ROWS);
    }
    Ok(entries)
}
