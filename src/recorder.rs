use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

struct RecordingProcess {
    child: Child,
    started_at: Instant,
    output_path: PathBuf,
    target_label: String,
}

fn process_slot() -> &'static Mutex<Option<RecordingProcess>> {
    static SLOT: OnceLock<Mutex<Option<RecordingProcess>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn last_recording_slot() -> &'static Mutex<Option<PathBuf>> {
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

#[allow(dead_code)]
pub fn is_installed() -> bool {
    Command::new("gpu-screen-recorder")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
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
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Videos"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Recordings");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn next_temp_output_path() -> PathBuf {
    let stamp = timestamp_string();
    std::env::temp_dir().join(format!("tybar_recording_{stamp}.mp4"))
}

fn timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Use `date` for a readable timestamp without adding a chrono dependency.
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

fn select_region_geometry() -> Result<String, String> {
    let output = Command::new("slurp")
        .args(["-f", "%wx%h+%x+%y"])
        .output()
        .map_err(|_| "Region recording requires `slurp` to be installed".to_string())?;
    if !output.status.success() {
        return Err("Region selection cancelled".to_string());
    }
    let geom = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if geom.is_empty() {
        return Err("Region selection was empty".to_string());
    }
    Ok(geom)
}

pub fn start_recording(cfg: &RecorderConfig) -> Result<PathBuf, String> {
    if is_recording() {
        return Err("Recording is already active".to_string());
    }

    let output_path = next_temp_output_path();
    let mut cmd = Command::new("gpu-screen-recorder");

    if cfg.target == "region" {
        let geom = select_region_geometry()?;
        cmd.args(["-w", "region", "-region", &geom]);
    } else if !cfg.target.is_empty() {
        cmd.args(["-w", &cfg.target]);
    } else {
        cmd.args(["-w", "screen"]);
    }

    cmd.args(["-f", &cfg.fps.to_string()]);
    cmd.args(["-q", &cfg.quality]);
    cmd.args(["-cursor", if cfg.include_cursor { "yes" } else { "no" }]);
    cmd.args(["-c", "mp4"]);

    match (cfg.record_system_audio, cfg.record_mic) {
        (true, true) => {
            cmd.args(["-a", "default_output|default_input"]);
        }
        (true, false) => {
            cmd.args(["-a", "default_output"]);
        }
        (false, true) => {
            cmd.args(["-a", "default_input"]);
        }
        (false, false) => {}
    }

    cmd.arg("-o").arg(&output_path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start gpu-screen-recorder: {e}"))?;

    if let Ok(mut slot) = process_slot().lock() {
        *slot = Some(RecordingProcess {
            child,
            started_at: Instant::now(),
            output_path: output_path.clone(),
            target_label: cfg.target_label.clone(),
        });
    }

    save_config(cfg);
    Ok(output_path)
}

pub fn stop_recording() -> Result<Option<PathBuf>, String> {
    let proc = process_slot()
        .lock()
        .ok()
        .and_then(|mut s| s.take());
    let Some(mut proc) = proc else {
        return Ok(None);
    };

    let pid = proc.child.id();
    // Send SIGINT so gpu-screen-recorder finalizes the MP4 container cleanly.
    let _ = Command::new("kill")
        .args(["-INT", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match proc.child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = proc.child.kill();
                let _ = proc.child.wait();
                break;
            }
        }
    }

    let path = proc.output_path;
    if path.exists() {
        if let Ok(mut last) = last_recording_slot().lock() {
            *last = Some(path.clone());
        }
        Ok(Some(path))
    } else {
        Ok(None)
    }
}

pub fn is_recording() -> bool {
    recording_status().is_some()
}

pub fn recording_status() -> Option<(Duration, PathBuf, String)> {
    let mut slot = process_slot().lock().ok()?;
    let proc = slot.as_mut()?;
    match proc.child.try_wait() {
        Ok(None) => Some((
            proc.started_at.elapsed(),
            proc.output_path.clone(),
            proc.target_label.clone(),
        )),
        _ => {
            let finished = slot.take();
            if let Some(p) = finished {
                if p.output_path.exists() {
                    if let Ok(mut last) = last_recording_slot().lock() {
                        *last = Some(p.output_path);
                    }
                }
            }
            None
        }
    }
}

pub fn last_recording_path() -> Option<PathBuf> {
    last_recording_slot().lock().ok().and_then(|s| s.clone())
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
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}
