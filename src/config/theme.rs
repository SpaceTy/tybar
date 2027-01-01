use std::sync::{OnceLock, RwLock};

use anyhow::Result;

use super::color_key::{ColorKey, ColorsConfig};
use super::color_math::{
    format_hex_rgb, parse_hex_color, rotate_accent_hue_speed, set_rotate_accent_hue_speed,
    tray_outline_enabled,
};
use super::Config;

pub(super) const DEFAULT_BACKGROUND_COLOR: &str = "#000000";
const DEFAULT_BACKGROUND_RGBA: u32 = 0x000000ff;
pub(super) const DEFAULT_ACCENT_COLOR: &str = "#89b4fa";
const DEFAULT_ACCENT_RGBA: u32 = 0x89b4faff;
pub(super) const DEFAULT_SECONDARY_ACCENT_COLOR: &str = "#cba6f7";
const DEFAULT_SECONDARY_ACCENT_RGBA: u32 = 0xcba6f7ff;
const DEFAULT_DISK_RGBA: u32 = 0x94e2d5ff;
const DEFAULT_POWER_RGBA: u32 = 0xf9e2afff;
const DEFAULT_SUCCESS_RGBA: u32 = 0xa6e3a1ff;
const DEFAULT_DANGER_RGBA: u32 = 0xf38ba8ff;
const DEFAULT_TEXT_RGBA: u32 = 0xcdd6f4ff;

#[derive(Clone, Copy)]
pub(super) struct ThemeColors {
    pub background: u32,
    pub accent: u32,
    pub secondary_accent: u32,
    pub switch: u32,
    pub slider: u32,
    pub cpu: u32,
    pub memory: u32,
    pub disk: u32,
    pub power: u32,
    pub success: u32,
    pub danger: u32,
    pub clock: u32,
    pub audio: u32,
    pub bluetooth: u32,
    pub updates: u32,
    pub quickfiles: u32,
    pub wifi_text: u32,
    pub wifi_icon: u32,
    pub highlight: u32,
    pub workspace_text: u32,
    pub arch_logo: u32,
    pub power_button: u32,
    pub text: u32,
    pub time_text: u32,
    pub hardware: u32,
    pub battery: u32,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            background: DEFAULT_BACKGROUND_RGBA,
            accent: DEFAULT_ACCENT_RGBA,
            secondary_accent: DEFAULT_SECONDARY_ACCENT_RGBA,
            switch: DEFAULT_ACCENT_RGBA,
            slider: DEFAULT_ACCENT_RGBA,
            cpu: DEFAULT_ACCENT_RGBA,
            memory: DEFAULT_SECONDARY_ACCENT_RGBA,
            disk: DEFAULT_DISK_RGBA,
            power: DEFAULT_POWER_RGBA,
            success: DEFAULT_SUCCESS_RGBA,
            danger: DEFAULT_DANGER_RGBA,
            clock: DEFAULT_SECONDARY_ACCENT_RGBA,
            audio: DEFAULT_ACCENT_RGBA,
            bluetooth: DEFAULT_ACCENT_RGBA,
            updates: DEFAULT_ACCENT_RGBA,
            quickfiles: DEFAULT_ACCENT_RGBA,
            wifi_text: DEFAULT_TEXT_RGBA,
            wifi_icon: DEFAULT_DANGER_RGBA,
            highlight: DEFAULT_ACCENT_RGBA,
            workspace_text: DEFAULT_TEXT_RGBA,
            arch_logo: DEFAULT_DANGER_RGBA,
            power_button: DEFAULT_DANGER_RGBA,
            text: 0xffffffff,
            time_text: 0xffffffff,
            hardware: 0xffffffff,
            battery: 0xffffffff,
        }
    }
}

impl ThemeColors {
    fn field_mut(&mut self, key: ColorKey) -> &mut u32 {
        match key {
            ColorKey::Background => &mut self.background,
            ColorKey::Accent => &mut self.accent,
            ColorKey::SecondaryAccent => &mut self.secondary_accent,
            ColorKey::Switch => &mut self.switch,
            ColorKey::Slider => &mut self.slider,
            ColorKey::Cpu => &mut self.cpu,
            ColorKey::Memory => &mut self.memory,
            ColorKey::Disk => &mut self.disk,
            ColorKey::Power => &mut self.power,
            ColorKey::Success => &mut self.success,
            ColorKey::Danger => &mut self.danger,
            ColorKey::Clock => &mut self.clock,
            ColorKey::Audio => &mut self.audio,
            ColorKey::Bluetooth => &mut self.bluetooth,
            ColorKey::Updates => &mut self.updates,
            ColorKey::Quickfiles => &mut self.quickfiles,
            ColorKey::WifiText => &mut self.wifi_text,
            ColorKey::WifiIcon => &mut self.wifi_icon,
            ColorKey::Highlight => &mut self.highlight,
            ColorKey::WorkspaceText => &mut self.workspace_text,
            ColorKey::ArchLogo => &mut self.arch_logo,
            ColorKey::PowerButton => &mut self.power_button,
            ColorKey::Text => &mut self.text,
            ColorKey::TimeText => &mut self.time_text,
            ColorKey::Hardware => &mut self.hardware,
            ColorKey::Battery => &mut self.battery,
        }
    }
}

static THEME_COLORS: OnceLock<RwLock<ThemeColors>> = OnceLock::new();

fn colors_lock() -> &'static RwLock<ThemeColors> {
    THEME_COLORS.get_or_init(|| RwLock::new(ThemeColors::default()))
}

pub(super) fn colors() -> ThemeColors {
    colors_lock().read().map(|g| *g).unwrap_or_default()
}

pub fn get_color(key: ColorKey) -> u32 {
    let mut c = colors();
    *c.field_mut(key)
}

pub fn couple_to_accent(key: ColorKey) {
    if matches!(key, ColorKey::Background | ColorKey::Accent) {
        return;
    }
    if let Ok(mut c) = colors_lock().write() {
        let accent = c.accent;
        *c.field_mut(key) = accent;
    }
}

pub fn set_color(key: ColorKey, rgba: u32) {
    if let Ok(mut c) = colors_lock().write() {
        match key {
            ColorKey::Accent => {
                let c = &mut *c;
                let prev = c.accent;
                c.accent = rgba;
                for slot in [
                    &mut c.secondary_accent,
                    &mut c.switch,
                    &mut c.slider,
                    &mut c.cpu,
                    &mut c.audio,
                    &mut c.bluetooth,
                    &mut c.updates,
                    &mut c.quickfiles,
                    &mut c.memory,
                    &mut c.clock,
                    &mut c.disk,
                    &mut c.power,
                    &mut c.success,
                    &mut c.danger,
                    &mut c.wifi_text,
                    &mut c.wifi_icon,
                    &mut c.highlight,
                    &mut c.workspace_text,
                    &mut c.arch_logo,
                    &mut c.power_button,
                    &mut c.text,
                    &mut c.time_text,
                    &mut c.hardware,
                    &mut c.battery,
                ] {
                    if *slot == prev {
                        *slot = rgba;
                    }
                }
            }
            ColorKey::SecondaryAccent => {
                let prev = c.secondary_accent;
                c.secondary_accent = rgba;
                if c.memory == prev {
                    c.memory = rgba;
                }
                if c.clock == prev {
                    c.clock = rgba;
                }
            }
            other => *c.field_mut(other) = rgba,
        }
    }
}

fn resolve_override(opt: &Option<String>, fallback: u32) -> u32 {
    opt.as_deref().and_then(parse_hex_color).unwrap_or(fallback)
}

pub fn init_theme_colors(
    background: &str,
    accent: &str,
    secondary_accent: &str,
    overrides: &ColorsConfig,
    rotate_speed: f32,
) {
    set_rotate_accent_hue_speed(rotate_speed);
    let background = parse_hex_color(background).unwrap_or(DEFAULT_BACKGROUND_RGBA);
    let accent = parse_hex_color(accent).unwrap_or(DEFAULT_ACCENT_RGBA);
    let secondary_accent =
        parse_hex_color(secondary_accent).unwrap_or(DEFAULT_SECONDARY_ACCENT_RGBA);
    let new_colors = ThemeColors {
        background,
        accent,
        secondary_accent,
        switch: resolve_override(&overrides.switch, accent),
        slider: resolve_override(&overrides.slider, accent),
        cpu: resolve_override(&overrides.cpu, accent),
        memory: resolve_override(&overrides.memory, secondary_accent),
        disk: resolve_override(&overrides.disk, DEFAULT_DISK_RGBA),
        power: resolve_override(&overrides.power, DEFAULT_POWER_RGBA),
        success: resolve_override(&overrides.success, DEFAULT_SUCCESS_RGBA),
        danger: resolve_override(&overrides.danger, DEFAULT_DANGER_RGBA),
        clock: resolve_override(&overrides.clock, secondary_accent),
        audio: resolve_override(&overrides.audio, accent),
        bluetooth: resolve_override(&overrides.bluetooth, accent),
        updates: resolve_override(&overrides.updates, accent),
        quickfiles: resolve_override(&overrides.quickfiles, accent),
        wifi_text: resolve_override(&overrides.wifi_text, DEFAULT_TEXT_RGBA),
        wifi_icon: resolve_override(&overrides.wifi_icon, DEFAULT_DANGER_RGBA),
        highlight: resolve_override(&overrides.highlight, accent),
        workspace_text: resolve_override(&overrides.workspace_text, DEFAULT_TEXT_RGBA),
        arch_logo: resolve_override(&overrides.arch_logo, DEFAULT_DANGER_RGBA),
        power_button: resolve_override(&overrides.power_button, DEFAULT_DANGER_RGBA),
        text: resolve_override(&overrides.text, 0xffffffff),
        time_text: resolve_override(&overrides.time_text, 0xffffffff),
        hardware: resolve_override(&overrides.hardware, 0xffffffff),
        battery: resolve_override(&overrides.battery, 0xffffffff),
    };
    if let Ok(mut guard) = colors_lock().write() {
        *guard = new_colors;
    }
}

pub fn save_colors_to_config() -> Result<()> {
    let c = colors();
    let mut cfg = Config::load();
    cfg.background_color = format_hex_rgb(c.background);
    cfg.accent_color = format_hex_rgb(c.accent);
    cfg.secondary_accent_color = format_hex_rgb(c.secondary_accent);
    cfg.rotate_accent_hue_speed = rotate_accent_hue_speed();
    cfg.show_tray_outline = tray_outline_enabled();
    cfg.colors = ColorsConfig {
        switch: Some(format_hex_rgb(c.switch)),
        slider: Some(format_hex_rgb(c.slider)),
        cpu: Some(format_hex_rgb(c.cpu)),
        memory: Some(format_hex_rgb(c.memory)),
        disk: Some(format_hex_rgb(c.disk)),
        power: Some(format_hex_rgb(c.power)),
        success: Some(format_hex_rgb(c.success)),
        danger: Some(format_hex_rgb(c.danger)),
        clock: Some(format_hex_rgb(c.clock)),
        audio: Some(format_hex_rgb(c.audio)),
        bluetooth: Some(format_hex_rgb(c.bluetooth)),
        updates: Some(format_hex_rgb(c.updates)),
        quickfiles: Some(format_hex_rgb(c.quickfiles)),
        wifi_text: Some(format_hex_rgb(c.wifi_text)),
        wifi_icon: Some(format_hex_rgb(c.wifi_icon)),
        highlight: Some(format_hex_rgb(c.highlight)),
        workspace_text: Some(format_hex_rgb(c.workspace_text)),
        arch_logo: Some(format_hex_rgb(c.arch_logo)),
        power_button: Some(format_hex_rgb(c.power_button)),
        text: Some(format_hex_rgb(c.text)),
        time_text: Some(format_hex_rgb(c.time_text)),
        hardware: Some(format_hex_rgb(c.hardware)),
        battery: Some(format_hex_rgb(c.battery)),
    };
    cfg.save()
}
