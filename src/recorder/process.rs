use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{last_recording_slot, next_temp_output_path, save_config, RecorderConfig};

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
    let proc = process_slot().lock().ok().and_then(|mut s| s.take());
    let Some(mut proc) = proc else {
        return Ok(None);
    };

    let pid = proc.child.id();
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
