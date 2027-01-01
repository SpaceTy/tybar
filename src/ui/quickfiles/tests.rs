use std::path::Path;
use std::time::{Duration, SystemTime};

use super::files::{directory, label, relative_time, scan, snapshot_downloads, DateRange};
use super::icons::file_icon;
use super::render_entries::selection_underline_fraction;

#[test]
fn completion_and_recent_files() {
    let dir = std::env::temp_dir().join(format!("tybar-quickfiles-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::create_dir(dir.join("Example")).unwrap();
    for name in ["Extra", "other", ".hidden", "pending.part", "pending.crdownload"] {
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
    let dir = std::env::temp_dir().join(format!("tybar-download-snapshot-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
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
    assert_eq!(DateRange::from_time(now - Duration::from_secs(600), now), DateRange::ThisHour);
    assert_eq!(DateRange::from_time(now - Duration::from_secs(7200), now), DateRange::ThisDay);
    assert_eq!(DateRange::from_time(now - Duration::from_secs(3 * 86_400), now), DateRange::ThisWeek);
    assert_eq!(DateRange::from_time(now - Duration::from_secs(10 * 86_400), now), DateRange::Earlier);
    assert_eq!(file_icon(Path::new("dir"), true).0, "📁");
    assert_eq!(file_icon(Path::new("photo.png"), false).0, "🖼");
    assert_eq!(file_icon(Path::new("clip.mp4"), false).0, "🎬");
    assert_eq!(file_icon(Path::new("track.mp3"), false).0, "🎵");
    assert_eq!(file_icon(Path::new("archive.zip"), false).0, "📦");
    assert_eq!(file_icon(Path::new("doc.pdf"), false).0, "📕");
    assert_eq!(file_icon(Path::new("main.rs"), false).0, "💻");
    assert_eq!(file_icon(Path::new("unknown.xyz"), false).0, "📄");
    assert_eq!(relative_time(now - Duration::from_secs(10), now), "just now");
    assert_eq!(relative_time(now - Duration::from_secs(300), now), "5m ago");
    assert_eq!(relative_time(now - Duration::from_secs(7200), now), "2h ago");
    assert_eq!(relative_time(now - Duration::from_secs(3 * 86_400), now), "3d ago");
}
