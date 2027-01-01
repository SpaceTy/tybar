use std::collections::BTreeMap;
use std::process::Command;

use anyhow::{bail, Result};

use super::{AccessPoint, WifiService};

// disallow_aps replaces the entire interface list. Keep the requested set across
// popup and Tybar restarts, scoped to this login and network interface.
pub(super) type Blocks = BTreeMap<String, String>;

pub(super) fn valid_bssid(value: &str) -> bool {
    value.len() == 17
        && value
            .split(':')
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn block_path(device: &str) -> Result<std::path::PathBuf> {
    anyhow::ensure!(!device.contains('/') && !device.is_empty());
    let socket = format!("/run/wpa_supplicant/{device}");
    let alias = format!("/var{socket}");
    let index = std::fs::read_to_string("/proc/net/unix")?
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            let inode = fields.nth(6)?;
            let name = fields.next()?;
            (name == socket || name == alias)
                .then(|| inode.parse::<u64>().ok())
                .flatten()
        })
        .ok_or_else(|| anyhow::anyhow!("No wpa_supplicant socket for {device}"))?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or_else(|| anyhow::anyhow!("No session directory"))?;
    Ok(std::path::PathBuf::from(runtime).join(format!("tybar-wifi-{index}.json")))
}

pub(super) fn read_blocks(device: &str) -> Result<Blocks> {
    match std::fs::read(block_path(device)?) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Blocks::new()),
        Err(e) => Err(e.into()),
    }
}

impl WifiService {
    pub fn toggle_block(&self, ssid: &str, ap: &AccessPoint) -> Result<()> {
        let path = block_path(&ap.device)?;
        let mut blocks = read_blocks(&ap.device)?;
        let value = update_blocks(&mut blocks, ssid, ap)?;
        let mut args = vec!["-i", &ap.device, "set", "disallow_aps"];
        if !value.is_empty() {
            args.push(&value);
        }
        let pending = path.with_extension("tmp");
        std::fs::write(&pending, serde_json::to_vec(&blocks)?)?;
        let mut output = Command::new("/usr/bin/wpa_cli")
            .env("LC_ALL", "C")
            .args(&args)
            .output()?;
        if !output.status.success()
            && String::from_utf8_lossy(&output.stderr).contains("Permission denied")
        {
            output = Command::new("pkexec")
                .arg("/usr/bin/wpa_cli")
                .args(&args)
                .output()?;
        }
        if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != "OK" {
            let _ = std::fs::remove_file(pending);
            bail!(
                "wpa_cli: {} {}",
                String::from_utf8_lossy(&output.stderr),
                String::from_utf8_lossy(&output.stdout)
            );
        }
        std::fs::rename(pending, path)?;
        Ok(())
    }
}

fn update_blocks(blocks: &mut Blocks, ssid: &str, ap: &AccessPoint) -> Result<String> {
    if ap.blocked {
        blocks.remove(&ap.bssid);
    } else {
        blocks.insert(ap.bssid.clone(), ssid.to_owned());
    }
    anyhow::ensure!(blocks.keys().all(|key| valid_bssid(key)));
    Ok(blocks
        .keys()
        .map(|b| format!("bssid {b}"))
        .collect::<Vec<_>>()
        .join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCAN: &str = r" :Cafe\:West:93:WPA2:AA\:BB\:CC\:DD\:EE\:01:wlan0:2437 MHz:6
*:Cafe\:West:42:WPA2:AA\:BB\:CC\:DD\:EE\:02:wlan0:5540 MHz:108";

    #[test]
    fn keeps_connected_summary_and_offline_blocks() {
        let networks = WifiService::parse_networks(SCAN, |_| {
            Blocks::from([
                ("AA:BB:CC:DD:EE:01".into(), "Cafe:West".into()),
                ("AA:BB:CC:DD:EE:03".into(), "Cafe:West".into()),
            ])
        });
        assert_eq!(networks.len(), 1);
        let network = &networks[0];
        assert_eq!(network.signal, 42);
        assert_eq!(network.aps.len(), 3);
        assert!(network.aps[0].connected);
        assert_eq!(network.aps[0].frequency_mhz, Some(5540));
        assert_eq!(network.aps[0].channel, Some(108));
        assert_eq!(network.aps[1].frequency_mhz, Some(2437));
        assert_eq!(network.aps[1].channel, Some(6));
        assert_eq!(network.aps[2].channel, None);
        assert_eq!(network.aps[1].signal, Some(93));
        assert!(network.aps[1].blocked);
        assert_eq!(network.aps[2].signal, None);
    }

    #[test]
    fn blocks_are_independent_and_last_unblock_clears_list() {
        let mut networks = WifiService::parse_networks(SCAN, |_| Blocks::new());
        let aps = &mut networks[0].aps;
        let mut blocks = Blocks::new();
        update_blocks(&mut blocks, "Cafe:West", &aps[0]).unwrap();
        assert_eq!(
            update_blocks(&mut blocks, "Cafe:West", &aps[1]).unwrap(),
            "bssid AA:BB:CC:DD:EE:01 bssid AA:BB:CC:DD:EE:02"
        );
        aps[0].blocked = true;
        aps[1].blocked = true;
        assert_eq!(
            update_blocks(&mut blocks, "Cafe:West", &aps[0]).unwrap(),
            "bssid AA:BB:CC:DD:EE:01"
        );
        assert_eq!(
            update_blocks(&mut blocks, "Cafe:West", &aps[1]).unwrap(),
            ""
        );
    }
}
