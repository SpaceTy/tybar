use std::collections::HashMap;
use std::process::Command;

use anyhow::{bail, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u8,
    pub security: String,
    pub connected: bool,
}

#[derive(Clone, Default)]
pub struct WifiService;

impl WifiService {
    pub fn new() -> Self {
        Self
    }

    pub fn is_enabled(&self) -> bool {
        Command::new("nmcli")
            .args(["radio", "wifi"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
            .unwrap_or(false)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<()> {
        let state = if enabled { "on" } else { "off" };
        let output = Command::new("nmcli")
            .args(["radio", "wifi", state])
            .output()?;
        if !output.status.success() {
            bail!(
                "nmcli radio wifi {} failed: {}",
                state,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }

    pub fn get_networks(&self) -> Vec<WifiNetwork> {
        self.get_networks_with_rescan(false)
    }

    pub fn rescan_networks(&self) -> Vec<WifiNetwork> {
        self.get_networks_with_rescan(true)
    }

    fn get_networks_with_rescan(&self, rescan: bool) -> Vec<WifiNetwork> {
        let rescan_arg = if rescan { "yes" } else { "no" };
        let output = match Command::new("nmcli")
            .args([
                "-t",
                "-f",
                "IN-USE,SSID,SIGNAL,SECURITY",
                "dev",
                "wifi",
                "list",
                "--rescan",
                rescan_arg,
            ])
            .output()
        {
            Ok(o) if o.status.success() => o,
            _ => return Vec::new(),
        };

        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut by_ssid: HashMap<String, WifiNetwork> = HashMap::new();

        for line in stdout.lines() {
            let fields = split_nmcli_line(line);
            if fields.len() < 4 {
                continue;
            }
            let connected = fields[0] == "*";
            let ssid = fields[1].trim().to_string();
            if ssid.is_empty() {
                continue;
            }
            let signal = fields[2].trim().parse::<u8>().unwrap_or(0);
            let security = {
                let s = fields[3].trim();
                if s.is_empty() || s == "--" {
                    "Open".to_string()
                } else {
                    s.to_string()
                }
            };

            let candidate = WifiNetwork {
                ssid: ssid.clone(),
                signal,
                security,
                connected,
            };

            match by_ssid.get(&ssid) {
                Some(existing)
                    if existing.connected
                        || (!candidate.connected && existing.signal >= candidate.signal) => {}
                _ => {
                    by_ssid.insert(ssid, candidate);
                }
            }
        }

        let mut networks: Vec<WifiNetwork> = by_ssid.into_values().collect();
        networks.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.signal.cmp(&a.signal))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        networks
    }

    pub fn connect(&self, ssid: &str) -> Result<()> {
        let output = Command::new("nmcli")
            .args(["dev", "wifi", "connect", ssid])
            .output()?;
        if !output.status.success() {
            bail!(
                "nmcli connect failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }

    pub fn disconnect(&self, ssid: &str) -> Result<()> {
        let output = Command::new("nmcli")
            .args(["con", "down", "id", ssid])
            .output()?;
        if !output.status.success() {
            bail!(
                "nmcli disconnect failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }
}

fn split_nmcli_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ':' => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
    }
    fields.push(current);
    fields
}
