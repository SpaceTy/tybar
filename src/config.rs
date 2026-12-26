use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use directories::ProjectDirs;
use anyhow::Result;

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct LayoutConfig {
    pub left: Vec<String>,
    pub center: Vec<String>,
    pub right: Vec<String>,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            left: vec![
                "arch".to_string(),
                "workspaces".to_string(),
                "language".to_string(),
                "network".to_string(),
            ],
            center: vec!["appmenu".to_string()],
            right: vec![
                "updates".to_string(),
                "audio".to_string(),
                "bluetooth".to_string(),
                "battery".to_string(),
                "hardware".to_string(),
                "tray".to_string(),
                "clock".to_string(),
                "exit".to_string(),
            ],
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub auto_hide_delay: u64,
    pub refresh_interval: u64,
    pub show_battery_levels: bool,
    pub show_device_addresses: bool,
    pub window_width: i32,
    pub window_height: i32,
    pub theme: String,
    pub enable_bluetooth_functionality: bool,
    pub world_clock_tz: String,
    pub timer_notification_message: String,
    pub timer_sound: String,
    pub layout: LayoutConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auto_hide_delay: 100,
            refresh_interval: 5000,
            show_battery_levels: true,
            show_device_addresses: true,
            window_width: 300,
            window_height: 400,
            theme: "auto".to_string(),
            enable_bluetooth_functionality: true,
            world_clock_tz: "America/New_York".to_string(),
            timer_notification_message: "Your quick timer is up.".to_string(),
            timer_sound: "/usr/share/sounds/freedesktop/stereo/complete.oga".to_string(),
            layout: LayoutConfig::default(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let config_path = Self::get_config_path();
        
        if let Some(path) = &config_path {
            if path.exists() {
                if let Ok(content) = fs::read_to_string(path) {
                    if let Ok(config) = toml::from_str(&content) {
                        return config;
                    }
                }
            }
        }

        let config = Self::default();
        config.save().ok(); // Try to save default config
        config
    }

    pub fn save(&self) -> Result<()> {
        if let Some(path) = Self::get_config_path() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let content = toml::to_string_pretty(self)?;
            fs::write(path, content)?;
        }
        Ok(())
    }

    fn get_config_path() -> Option<PathBuf> {
        ProjectDirs::from("", "", "tybar")
            .map(|proj_dirs| proj_dirs.config_dir().join("config.toml"))
    }
}