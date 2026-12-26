use std::process::Command;

use anyhow::{anyhow, Result};

pub struct AudioService;

impl AudioService {
    pub fn get_sink_volume() -> Result<f64> {
        let output = Command::new("pactl")
            .arg("get-sink-volume")
            .arg("@DEFAULT_SINK@")
            .output()?;

        if !output.status.success() {
            return Err(anyhow!("Failed to get sink volume"));
        }

        let stdout = String::from_utf8(output.stdout)?;
        Self::parse_volume(&stdout)
    }

    pub fn set_sink_volume(volume: f64) -> Result<()> {
        let clamped = volume.clamp(0.0, 100.0).round() as u32;
        let volume_str = format!("{clamped}%");
        let status = Command::new("pactl")
            .arg("set-sink-volume")
            .arg("@DEFAULT_SINK@")
            .arg(&volume_str)
            .status()?;

        if !status.success() {
            return Err(anyhow!("Failed to set sink volume"));
        }
        Ok(())
    }

    pub fn get_sink_mute() -> Result<bool> {
        let output = Command::new("pactl")
            .arg("get-sink-mute")
            .arg("@DEFAULT_SINK@")
            .output()?;

        if !output.status.success() {
            return Err(anyhow!("Failed to get sink mute status"));
        }

        let stdout = String::from_utf8(output.stdout)?;
        Ok(stdout.contains("yes"))
    }

    pub fn set_sink_mute(mute: bool) -> Result<()> {
        let mute_str = if mute { "1" } else { "0" };
        let status = Command::new("pactl")
            .arg("set-sink-mute")
            .arg("@DEFAULT_SINK@")
            .arg(mute_str)
            .status()?;

        if !status.success() {
            return Err(anyhow!("Failed to set sink mute"));
        }
        Ok(())
    }

    pub fn get_source_volume() -> Result<f64> {
        let output = Command::new("pactl")
            .arg("get-source-volume")
            .arg("@DEFAULT_SOURCE@")
            .output()?;

        if !output.status.success() {
            return Err(anyhow!("Failed to get source volume"));
        }

        let stdout = String::from_utf8(output.stdout)?;
        Self::parse_volume(&stdout)
    }

    pub fn set_source_volume(volume: f64) -> Result<()> {
        let clamped = volume.clamp(0.0, 100.0).round() as u32;
        let volume_str = format!("{clamped}%");
        let status = Command::new("pactl")
            .arg("set-source-volume")
            .arg("@DEFAULT_SOURCE@")
            .arg(&volume_str)
            .status()?;

        if !status.success() {
            return Err(anyhow!("Failed to set source volume"));
        }
        Ok(())
    }

    pub fn get_source_mute() -> Result<bool> {
        let output = Command::new("pactl")
            .arg("get-source-mute")
            .arg("@DEFAULT_SOURCE@")
            .output()?;

        if !output.status.success() {
            return Err(anyhow!("Failed to get source mute status"));
        }

        let stdout = String::from_utf8(output.stdout)?;
        Ok(stdout.contains("yes"))
    }

    pub fn set_source_mute(mute: bool) -> Result<()> {
        let mute_str = if mute { "1" } else { "0" };
        let status = Command::new("pactl")
            .arg("set-source-mute")
            .arg("@DEFAULT_SOURCE@")
            .arg(mute_str)
            .status()?;

        if !status.success() {
            return Err(anyhow!("Failed to set source mute"));
        }
        Ok(())
    }

    fn parse_volume(output: &str) -> Result<f64> {
        for token in output.split_whitespace() {
            if let Some(num) = token.strip_suffix('%') {
                if let Ok(val) = num.parse::<f64>() {
                    return Ok(val.clamp(0.0, 100.0));
                }
            }
        }
        Err(anyhow!("Could not parse volume"))
    }
}
