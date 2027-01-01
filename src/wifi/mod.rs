mod blocks;

use std::collections::HashMap;
use std::process::Command;

use anyhow::{bail, Result};

use blocks::{read_blocks, valid_bssid, Blocks};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPoint {
    pub device: String,
    pub bssid: String,
    pub signal: Option<u8>,
    pub frequency_mhz: Option<u32>,
    pub channel: Option<u16>,
    pub connected: bool,
    pub blocked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub aps: Vec<AccessPoint>,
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
                "IN-USE,SSID,SIGNAL,SECURITY,BSSID,DEVICE,FREQ,CHAN",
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
        Self::parse_networks(&stdout, |device| read_blocks(device).unwrap_or_default())
    }

    pub(crate) fn parse_networks(stdout: &str, load: impl Fn(&str) -> Blocks) -> Vec<WifiNetwork> {
        let mut devices = HashMap::new();
        let mut by_ssid: HashMap<String, WifiNetwork> = HashMap::new();

        for line in stdout.lines() {
            let fields = split_nmcli_line(line);
            if fields.len() < 8 || !valid_bssid(&fields[4]) {
                continue;
            }
            let connected = fields[0] == "*";
            let ssid = fields[1].clone();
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

            let device = fields[5].clone();
            let bssid = fields[4].to_ascii_uppercase();
            let blocks = devices
                .entry(device.clone())
                .or_insert_with(|| load(&device));
            let network = by_ssid.entry(ssid.clone()).or_insert_with(|| WifiNetwork {
                ssid,
                signal,
                security: security.clone(),
                connected,
                aps: Vec::new(),
            });
            if connected || (!network.connected && signal > network.signal) {
                network.signal = signal;
                network.security = security;
                network.connected = connected;
            }
            network.aps.push(AccessPoint {
                device,
                blocked: blocks.contains_key(&bssid),
                bssid,
                signal: Some(signal),
                frequency_mhz: fields[6]
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|v| *v > 0),
                channel: fields[7].trim().parse().ok().filter(|v| *v > 0),
                connected,
            });
        }

        for (device, blocks) in devices {
            for (bssid, ssid) in blocks {
                if let Some(network) = by_ssid.get_mut(&ssid) {
                    if !network
                        .aps
                        .iter()
                        .any(|ap| ap.device == device && ap.bssid == bssid)
                    {
                        network.aps.push(AccessPoint {
                            device: device.clone(),
                            bssid,
                            signal: None,
                            frequency_mhz: None,
                            channel: None,
                            connected: false,
                            blocked: true,
                        });
                    }
                }
            }
        }
        let mut networks: Vec<WifiNetwork> = by_ssid.into_values().collect();
        for network in &mut networks {
            network
                .aps
                .sort_by_key(|ap| std::cmp::Reverse((ap.connected, ap.signal)));
        }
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
            ':' => fields.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    fields.push(current);
    fields
}
