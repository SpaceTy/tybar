use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;

const SECONDS_PER_24H: i64 = 24 * 60 * 60;
const MAX_STORED_LINES: usize = 2000;
const PRUNE_SIZE_THRESHOLD_BYTES: u64 = (MAX_STORED_LINES as u64) * 16;

#[derive(Debug, Clone, Copy)]
pub struct BatterySample {
    pub timestamp: i64,
    pub pct: u32,
}

fn battery_sysfs_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        for bat in ["BAT1", "BAT0"] {
            let base = PathBuf::from(format!("/sys/class/power_supply/{bat}"));
            if base.join("capacity").is_file() {
                return Some(base);
            }
        }
        None
    })
    .as_deref()
}

pub fn read_battery_sysfs() -> (u32, bool, bool) {
    let Some(base) = battery_sysfs_dir() else {
        return (0, false, false);
    };
    let Ok(cap) = fs::read_to_string(base.join("capacity")) else {
        return (0, false, false);
    };
    let pct = cap.trim().parse::<u32>().unwrap_or(0);
    let status = fs::read_to_string(base.join("status")).unwrap_or_default();
    let trimmed = status.trim();
    let charging = trimmed.eq_ignore_ascii_case("charging");
    let plugged =
        trimmed.eq_ignore_ascii_case("full") || trimmed.eq_ignore_ascii_case("not charging");
    (pct, charging, plugged)
}

pub fn read_power_watts_sysfs() -> String {
    let Some(base) = battery_sysfs_dir() else {
        return "N/A".to_string();
    };
    if let Ok(raw) = fs::read_to_string(base.join("power_now")) {
        if let Ok(uw) = raw.trim().parse::<f64>() {
            return format!("{:.1} W", uw / 1_000_000.0);
        }
    }
    "N/A".to_string()
}

pub fn battery_history_path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        ProjectDirs::from("", "", "tybar")
            .map(|proj_dirs| proj_dirs.config_dir().join("battery_history.txt"))
    })
    .as_deref()
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn append_sample(pct: u32) {
    let Some(path) = battery_history_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let now = now_unix_secs();
    let pct = pct.min(100);
    let line = format!("{now} {pct}\n");

    let file_len = if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
        file.metadata().map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };

    // Only read & prune when the file actually grows past the threshold.
    if file_len > PRUNE_SIZE_THRESHOLD_BYTES {
        if let Ok(content) = fs::read_to_string(path) {
            if content.lines().count() > MAX_STORED_LINES {
                let cutoff = now - SECONDS_PER_24H;
                let mut kept = String::with_capacity(content.len());
                for l in content.lines() {
                    if let Some(sample) = parse_line(l) {
                        if sample.timestamp >= cutoff {
                            kept.push_str(l);
                            kept.push('\n');
                        }
                    }
                }
                let _ = fs::write(path, kept);
            }
        }
    }
}

pub fn load_last_24h() -> Vec<BatterySample> {
    let Some(path) = battery_history_path() else {
        return Vec::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };

    let cutoff = now_unix_secs() - SECONDS_PER_24H;
    content
        .lines()
        .filter_map(parse_line)
        .filter(|s| s.timestamp >= cutoff)
        .collect()
}

fn parse_line(line: &str) -> Option<BatterySample> {
    let mut parts = line.split_whitespace();
    let timestamp = parts.next()?.parse::<i64>().ok()?;
    let pct = parts.next()?.parse::<u32>().ok()?.min(100);
    Some(BatterySample { timestamp, pct })
}
