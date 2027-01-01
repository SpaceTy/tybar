use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/bluetooth.svg" => Some(include_bytes!("../assets/icons/bluetooth.svg").as_slice()),
            "icons/wifi.svg" => Some(include_bytes!("../assets/icons/wifi.svg").as_slice()),
            "icons/wifi-1.svg" => Some(include_bytes!("../assets/icons/wifi-1.svg").as_slice()),
            "icons/wifi-2.svg" => Some(include_bytes!("../assets/icons/wifi-2.svg").as_slice()),
            "icons/wifi-3.svg" => Some(include_bytes!("../assets/icons/wifi-3.svg").as_slice()),
            "icons/wifi-bar-1.svg" => {
                Some(include_bytes!("../assets/icons/wifi-bar-1.svg").as_slice())
            }
            "icons/wifi-bar-2.svg" => {
                Some(include_bytes!("../assets/icons/wifi-bar-2.svg").as_slice())
            }
            "icons/wifi-bar-3.svg" => {
                Some(include_bytes!("../assets/icons/wifi-bar-3.svg").as_slice())
            }
            "icons/wifi-bar-4.svg" => {
                Some(include_bytes!("../assets/icons/wifi-bar-4.svg").as_slice())
            }
            "icons/refresh.svg" => Some(include_bytes!("../assets/icons/refresh.svg").as_slice()),
            "icons/settings.svg" => Some(include_bytes!("../assets/icons/settings.svg").as_slice()),
            "icons/close.svg" => Some(include_bytes!("../assets/icons/close.svg").as_slice()),
            "icons/audio-headphones.svg" => {
                Some(include_bytes!("../assets/icons/audio-headphones.svg").as_slice())
            }
            "icons/input-keyboard.svg" => {
                Some(include_bytes!("../assets/icons/input-keyboard.svg").as_slice())
            }
            "icons/input-mouse.svg" => {
                Some(include_bytes!("../assets/icons/input-mouse.svg").as_slice())
            }
            "icons/input-tablet.svg" => {
                Some(include_bytes!("../assets/icons/input-tablet.svg").as_slice())
            }
            "icons/phone.svg" => Some(include_bytes!("../assets/icons/phone.svg").as_slice()),
            "icons/computer.svg" => Some(include_bytes!("../assets/icons/computer.svg").as_slice()),
            "icons/camera-photo.svg" => {
                Some(include_bytes!("../assets/icons/camera-photo.svg").as_slice())
            }
            "icons/camera-video.svg" => {
                Some(include_bytes!("../assets/icons/camera-video.svg").as_slice())
            }
            "icons/display-brightness.svg" => {
                Some(include_bytes!("../assets/icons/display-brightness.svg").as_slice())
            }
            "icons/audio-volume-high.svg" => {
                Some(include_bytes!("../assets/icons/audio-volume-high.svg").as_slice())
            }
            "icons/audio-volume-muted.svg" => {
                Some(include_bytes!("../assets/icons/audio-volume-muted.svg").as_slice())
            }
            "icons/audio-input-microphone.svg" => {
                Some(include_bytes!("../assets/icons/audio-input-microphone.svg").as_slice())
            }
            "icons/microphone-sensitivity-muted.svg" => {
                Some(include_bytes!("../assets/icons/microphone-sensitivity-muted.svg").as_slice())
            }
            "icons/power.svg" => Some(include_bytes!("../assets/icons/power.svg").as_slice()),
            "icons/logout.svg" => Some(include_bytes!("../assets/icons/logout.svg").as_slice()),
            "icons/reboot.svg" => Some(include_bytes!("../assets/icons/reboot.svg").as_slice()),
            "icons/arch.svg" => Some(include_bytes!("../assets/icons/arch.svg").as_slice()),
            "icons/apps.svg" => Some(include_bytes!("../assets/icons/apps.svg").as_slice()),
            "icons/quickfiles.svg" => Some(include_bytes!("../assets/icons/quickfiles.svg").as_slice()),
            "icons/folder.svg" => Some(include_bytes!("../assets/icons/folder.svg").as_slice()),
            "icons/clipboard.svg" => Some(include_bytes!("../assets/icons/clipboard.svg").as_slice()),
            "icons/download.svg" => Some(include_bytes!("../assets/icons/download.svg").as_slice()),
            "icons/terminal.svg" => Some(include_bytes!("../assets/icons/terminal.svg").as_slice()),
            "icons/cpu.svg" => Some(include_bytes!("../assets/icons/cpu.svg").as_slice()),
            "icons/battery.svg" => Some(include_bytes!("../assets/icons/battery.svg").as_slice()),
            "icons/battery-charging.svg" => {
                Some(include_bytes!("../assets/icons/battery-charging.svg").as_slice())
            }
            "icons/corner-left.svg" => {
                Some(include_bytes!("../assets/icons/corner-left.svg").as_slice())
            }
            "icons/corner-right.svg" => {
                Some(include_bytes!("../assets/icons/corner-right.svg").as_slice())
            }
            _ => None,
        };

        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
