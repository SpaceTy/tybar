use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use anyhow::{anyhow, Result};

pub struct BrightnessService;

fn screen_backlight_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let entries = fs::read_dir("/sys/class/backlight").ok()?;
        let mut best: Option<PathBuf> = None;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.join("brightness").is_file() && path.join("max_brightness").is_file() {
                best = Some(path);
                break;
            }
        }
        best
    })
    .as_deref()
}

fn kbd_backlight_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let smc = PathBuf::from("/sys/class/leds/smc::kbd_backlight");
        if smc.join("brightness").is_file() && smc.join("max_brightness").is_file() {
            return Some(smc);
        }
        let entries = fs::read_dir("/sys/class/leds").ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.contains("kbd_backlight") {
                let path = entry.path();
                if path.join("brightness").is_file() && path.join("max_brightness").is_file() {
                    return Some(path);
                }
            }
        }
        None
    })
    .as_deref()
}

fn read_sysfs_percent(dir: &Path) -> Result<f64> {
    let cur = fs::read_to_string(dir.join("brightness"))?
        .trim()
        .parse::<f64>()?;
    let max = fs::read_to_string(dir.join("max_brightness"))?
        .trim()
        .parse::<f64>()?;
    if max <= 0.0 {
        return Ok(0.0);
    }
    Ok(((cur / max) * 100.0).clamp(0.0, 100.0))
}

impl BrightnessService {
    pub fn has_kbd_brightness() -> bool {
        kbd_backlight_dir().is_some()
    }

    pub fn get_screen_brightness() -> Result<f64> {
        if let Some(dir) = screen_backlight_dir() {
            if let Ok(pct) = read_sysfs_percent(dir) {
                return Ok(pct);
            }
        }
        Self::get_brightness(None)
    }

    pub fn set_screen_brightness(percent: f64) -> Result<()> {
        Self::set_brightness(None, percent)
    }

    pub fn get_kbd_brightness() -> Result<f64> {
        if let Some(dir) = kbd_backlight_dir() {
            return read_sysfs_percent(dir);
        }
        Err(anyhow!("No keyboard backlight device"))
    }

    pub fn set_kbd_brightness(percent: f64) -> Result<()> {
        if let Some(dir) = kbd_backlight_dir() {
            if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
                return Self::set_brightness(Some(name), percent);
            }
        }
        Self::set_brightness(Some("smc::kbd_backlight"), percent)
            .or_else(|_| Self::set_brightness(Some("*kbd_backlight*"), percent))
            .or_else(|_| Self::set_brightness(Some("*::kbd_backlight"), percent))
    }

    fn get_brightness(device: Option<&str>) -> Result<f64> {
        let mut cmd = Command::new("brightnessctl");
        if let Some(dev) = device {
            cmd.arg("--device").arg(dev);
        }
        cmd.arg("get");

        let output = cmd.output()?;
        if !output.status.success() {
            return Err(anyhow!("Failed to get brightness"));
        }
        let current = String::from_utf8(output.stdout)?.trim().parse::<f64>()?;

        let mut cmd_max = Command::new("brightnessctl");
        if let Some(dev) = device {
            cmd_max.arg("--device").arg(dev);
        }
        cmd_max.arg("max");

        let output_max = cmd_max.output()?;
        if !output_max.status.success() {
            return Err(anyhow!("Failed to get max brightness"));
        }
        let max = String::from_utf8(output_max.stdout)?.trim().parse::<f64>()?;

        if max == 0.0 {
            return Ok(0.0);
        }

        Ok(((current / max) * 100.0).clamp(0.0, 100.0))
    }

    fn set_brightness(device: Option<&str>, percent: f64) -> Result<()> {
        let clamped = percent.clamp(0.0, 100.0).round() as u32;
        let val_str = format!("{clamped}%");
        let mut cmd = Command::new("brightnessctl");
        if let Some(dev) = device {
            cmd.arg("--device").arg(dev);
        }
        cmd.arg("set").arg(val_str);

        let status = cmd.status()?;
        if !status.success() {
            return Err(anyhow!("Failed to set brightness"));
        }
        Ok(())
    }
}
