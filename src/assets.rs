use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/bluetooth.svg" => Some(include_bytes!("../assets/icons/bluetooth.svg").as_slice()),
            "icons/wifi.svg" => Some(include_bytes!("../assets/icons/wifi.svg").as_slice()),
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
            _ => None,
        };

        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
