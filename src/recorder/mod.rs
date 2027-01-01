mod process;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use process::{
    is_recording, last_recording_path, recording_status, start_recording, stop_recording,
};

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub id: String,
    #[allow(dead_code)]
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct RecorderConfig {
    /// Monitor id (e.g. "eDP-1") or "region".
    pub target: String,
    pub target_label: String,
    pub fps: u32,
    pub quality: String,
    pub record_system_audio: bool,
    pub record_mic: bool,
    pub include_cursor: bool,
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            target: String::new(),
            target_label: "Monitor".to_string(),
            fps: 60,
            quality: "high".to_string(),
            record_system_audio: true,
            record_mic: false,
            include_cursor: true,
        }
    }
}

pub(super) fn last_recording_slot() -> &'static Mutex<Option<PathBuf>> {
    static SLOT: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn last_config_slot() -> &'static Mutex<Option<RecorderConfig>> {
    static SLOT: OnceLock<Mutex<Option<RecorderConfig>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn load_saved_config() -> RecorderConfig {
    last_config_slot()
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .unwrap_or_default()
}

pub fn save_config(cfg: &RecorderConfig) {
    if let Ok(mut s) = last_config_slot().lock() {
        *s = Some(cfg.clone());
    }
}

pub fn list_monitors() -> Vec<MonitorInfo> {
    let Ok(output) = Command::new("gpu-screen-recorder")
        .arg("--list-monitors")
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (id, res) = line.split_once('|').unwrap_or((line, ""));
            let label = if res.is_empty() {
                id.to_string()
            } else {
                format!("{id} ({res})")
            };
            Some(MonitorInfo {
                id: id.to_string(),
                label,
            })
        })
        .collect()
}

pub fn output_dir() -> PathBuf {
    let base = std::env::var_os("XDG_VIDEOS_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Videos")))
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Recordings");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub(super) fn next_temp_output_path() -> PathBuf {
    let stamp = timestamp_string();
    std::env::temp_dir().join(format!("tybar_recording_{stamp}.mp4"))
}

fn timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Command::new("date")
        .arg("+%Y-%m-%d_%H-%M-%S")
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| secs.to_string())
}

pub fn prompt_save_path(default_name: &str) -> Option<PathBuf> {
    let default_full = output_dir().join(default_name);
    let output = Command::new("zenity")
        .args([
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title=Save Recording",
            &format!("--filename={}", default_full.display()),
            "--file-filter=MP4 video | *.mp4",
        ])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let chosen = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if chosen.is_empty() {
        return None;
    }
    let mut path = PathBuf::from(chosen);
    if path.extension().is_none() {
        path.set_extension("mp4");
    }
    Some(path)
}

pub fn save_recording_to(src: &std::path::Path, dst: &std::path::Path) -> Result<PathBuf, String> {
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::rename(src, dst).is_ok() {
        let p = dst.to_path_buf();
        if let Ok(mut last) = last_recording_slot().lock() {
            *last = Some(p.clone());
        }
        return Ok(p);
    }
    std::fs::copy(src, dst).map_err(|e| format!("Failed to save recording: {e}"))?;
    let _ = std::fs::remove_file(src);
    let p = dst.to_path_buf();
    if let Ok(mut last) = last_recording_slot().lock() {
        *last = Some(p.clone());
    }
    Ok(p)
}

pub fn open_recordings_dir() {
    let dir = output_dir();
    let _ = Command::new("xdg-open")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn format_duration(d: Duration) -> String {
    let total = d.as_secs();
    format!("{:02}:{:02}", total / 60, total % 60)
}
