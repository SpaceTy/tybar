use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;

const SECONDS_PER_24H: i64 = 24 * 60 * 60;
const MAX_STORED_LINES: usize = 2000;

#[derive(Debug, Clone, Copy)]
pub struct BatterySample {
    pub timestamp: i64,
    pub pct: u32,
}

pub fn battery_history_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "tybar")
        .map(|proj_dirs| proj_dirs.config_dir().join("battery_history.txt"))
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

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }

    // Periodically prune entries older than 24h so the file stays small.
    if let Ok(content) = fs::read_to_string(&path) {
        let line_count = content.lines().count();
        if line_count > MAX_STORED_LINES {
            let cutoff = now - SECONDS_PER_24H;
            let mut kept = String::new();
            for l in content.lines() {
                if let Some(sample) = parse_line(l) {
                    if sample.timestamp >= cutoff {
                        kept.push_str(l);
                        kept.push('\n');
                    }
                }
            }
            let _ = fs::write(&path, kept);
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
