use std::process::Command;

use anyhow::{anyhow, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub name: String,
    pub description: String,
    pub is_default: bool,
}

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

    pub fn get_default_sink() -> Result<String> {
        let output = Command::new("pactl").arg("get-default-sink").output()?;
        if !output.status.success() {
            return Err(anyhow!("Failed to get default sink"));
        }
        Ok(String::from_utf8(output.stdout)?.trim().to_string())
    }

    pub fn set_default_sink(name: &str) -> Result<()> {
        let status = Command::new("pactl")
            .arg("set-default-sink")
            .arg(name)
            .status()?;
        if !status.success() {
            return Err(anyhow!("Failed to set default sink"));
        }
        Ok(())
    }

    pub fn get_default_source() -> Result<String> {
        let output = Command::new("pactl").arg("get-default-source").output()?;
        if !output.status.success() {
            return Err(anyhow!("Failed to get default source"));
        }
        Ok(String::from_utf8(output.stdout)?.trim().to_string())
    }

    pub fn set_default_source(name: &str) -> Result<()> {
        let status = Command::new("pactl")
            .arg("set-default-source")
            .arg(name)
            .status()?;
        if !status.success() {
            return Err(anyhow!("Failed to set default source"));
        }
        Ok(())
    }

    pub fn list_sinks() -> Result<Vec<AudioDevice>> {
        let default = Self::get_default_sink().unwrap_or_default();
        let output = Command::new("pactl").args(["list", "sinks"]).output()?;
        if !output.status.success() {
            return Err(anyhow!("Failed to list sinks"));
        }
        let stdout = String::from_utf8(output.stdout)?;
        Ok(Self::parse_devices(&stdout, &default, false))
    }

    pub fn list_sources() -> Result<Vec<AudioDevice>> {
        let default = Self::get_default_source().unwrap_or_default();
        let output = Command::new("pactl").args(["list", "sources"]).output()?;
        if !output.status.success() {
            return Err(anyhow!("Failed to list sources"));
        }
        let stdout = String::from_utf8(output.stdout)?;
        Ok(Self::parse_devices(&stdout, &default, true))
    }

    fn parse_devices(output: &str, default_name: &str, skip_monitors: bool) -> Vec<AudioDevice> {
        let mut devices = Vec::new();
        let mut current_name: Option<String> = None;
        let mut current_desc: Option<String> = None;

        let flush = |name: &mut Option<String>,
                     desc: &mut Option<String>,
                     devices: &mut Vec<AudioDevice>| {
            if let Some(n) = name.take() {
                let d = desc.take().unwrap_or_else(|| n.clone());
                if skip_monitors && n.ends_with(".monitor") {
                    return;
                }
                devices.push(AudioDevice {
                    is_default: n == default_name,
                    name: n,
                    description: d,
                });
            } else {
                *desc = None;
            }
        };

        for line in output.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("Sink #") || trimmed.starts_with("Source #") {
                flush(&mut current_name, &mut current_desc, &mut devices);
            } else if let Some(val) = trimmed.strip_prefix("Name:") {
                current_name = Some(val.trim().to_string());
            } else if let Some(val) = trimmed.strip_prefix("Description:") {
                current_desc = Some(val.trim().to_string());
            }
        }
        flush(&mut current_name, &mut current_desc, &mut devices);

        devices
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
