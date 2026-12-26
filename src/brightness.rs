use std::process::Command;

use anyhow::{anyhow, Result};

pub struct BrightnessService;

impl BrightnessService {
    pub fn get_screen_brightness() -> Result<f64> {
        Self::get_brightness(None)
    }

    pub fn set_screen_brightness(percent: f64) -> Result<()> {
        Self::set_brightness(None, percent)
    }

    pub fn get_kbd_brightness() -> Result<f64> {
        Self::get_brightness(Some("smc::kbd_backlight"))
            .or_else(|_| Self::get_brightness(Some("*kbd_backlight*")))
            .or_else(|_| Self::get_brightness(Some("*::kbd_backlight")))
    }

    pub fn set_kbd_brightness(percent: f64) -> Result<()> {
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
