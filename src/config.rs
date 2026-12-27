use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{OnceLock, RwLock};
use directories::ProjectDirs;
use anyhow::Result;

const DEFAULT_BACKGROUND_COLOR: &str = "#000000";
const DEFAULT_BACKGROUND_RGBA: u32 = 0x000000ff;
const DEFAULT_ACCENT_COLOR: &str = "#89b4fa";
const DEFAULT_ACCENT_RGBA: u32 = 0x89b4faff;
const DEFAULT_SECONDARY_ACCENT_COLOR: &str = "#cba6f7";
const DEFAULT_SECONDARY_ACCENT_RGBA: u32 = 0xcba6f7ff;

const DEFAULT_DISK_RGBA: u32 = 0x94e2d5ff;
const DEFAULT_POWER_RGBA: u32 = 0xf9e2afff;
const DEFAULT_SUCCESS_RGBA: u32 = 0xa6e3a1ff;
const DEFAULT_DANGER_RGBA: u32 = 0xf38ba8ff;
const DEFAULT_TEXT_RGBA: u32 = 0xcdd6f4ff;

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct ColorsConfig {
    pub switch: Option<String>,
    pub slider: Option<String>,
    pub cpu: Option<String>,
    pub memory: Option<String>,
    pub disk: Option<String>,
    pub power: Option<String>,
    pub success: Option<String>,
    pub danger: Option<String>,
    pub clock: Option<String>,
    pub audio: Option<String>,
    pub bluetooth: Option<String>,
    pub updates: Option<String>,
    pub quickfiles: Option<String>,
    pub wifi_text: Option<String>,
    pub wifi_icon: Option<String>,
    pub highlight: Option<String>,
    pub workspace_text: Option<String>,
    pub arch_logo: Option<String>,
    pub power_button: Option<String>,
    pub text: Option<String>,
    pub time_text: Option<String>,
    pub hardware: Option<String>,
    pub battery: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorKey {
    Background,
    Accent,
    SecondaryAccent,
    Switch,
    Slider,
    Cpu,
    Memory,
    Disk,
    Power,
    Success,
    Danger,
    Clock,
    Audio,
    Bluetooth,
    Updates,
    Quickfiles,
    WifiText,
    WifiIcon,
    Highlight,
    WorkspaceText,
    ArchLogo,
    PowerButton,
    Text,
    TimeText,
    Hardware,
    Battery,
}

impl ColorKey {
    pub const ALL: &'static [ColorKey] = &[
        Self::Background,
        Self::Accent,
        Self::SecondaryAccent,
        Self::Switch,
        Self::Slider,
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Power,
        Self::Success,
        Self::Danger,
        Self::Clock,
        Self::Audio,
        Self::Bluetooth,
        Self::Updates,
        Self::Quickfiles,
        Self::WifiText,
        Self::WifiIcon,
        Self::Highlight,
        Self::WorkspaceText,
        Self::ArchLogo,
        Self::PowerButton,
        Self::Text,
        Self::TimeText,
        Self::Hardware,
        Self::Battery,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Background => "Background",
            Self::Accent => "Accent",
            Self::SecondaryAccent => "Secondary",
            Self::Switch => "Switch",
            Self::Slider => "Slider",
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Disk => "Disk",
            Self::Power => "Power",
            Self::Success => "Success",
            Self::Danger => "Danger",
            Self::Clock => "Clock",
            Self::Audio => "Audio",
            Self::Bluetooth => "Bluetooth",
            Self::Updates => "Updates",
            Self::Quickfiles => "Quickfiles",
            Self::WifiText => "WiFi Text",
            Self::WifiIcon => "WiFi Icon",
            Self::Highlight => "Highlight",
            Self::WorkspaceText => "WS Text",
            Self::ArchLogo => "Arch Logo",
            Self::PowerButton => "Power Btn",
            Self::Text => "Text",
            Self::TimeText => "Time Text",
            Self::Hardware => "Hardware",
            Self::Battery => "Battery",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Background => "Topbar, popup panels, and corner fillets",
            Self::Accent => "Primary accent; linked colors follow it",
            Self::SecondaryAccent => "Secondary accent for highlights",
            Self::Switch => "Active toggle switch backgrounds and dots",
            Self::Slider => "Volume, brightness, and theme slider fills",
            Self::Cpu => "CPU chip in topbar and CPU bar in Hardware",
            Self::Memory => "Memory chip in topbar and RAM bar in Hardware",
            Self::Disk => "Disk chip in topbar and Disk bar in Hardware",
            Self::Power => "Power chip, warning battery, timer paused tint",
            Self::Success => "Connected Wi-Fi, charging battery, Start button",
            Self::Danger => "Muted audio, low battery, timer alerts, errors",
            Self::Clock => "World clock time inside the Clocks popup",
            Self::Audio => "Audio icon in the topbar",
            Self::Bluetooth => "Bluetooth icon in the topbar",
            Self::Updates => "Updates icon in the topbar and popup accents",
            Self::Quickfiles => "Quickfiles folder icon in the topbar",
            Self::WifiText => "Connected network name in the topbar",
            Self::WifiIcon => "Wi-Fi icon in the topbar",
            Self::Highlight => "Focused workspace pill highlight",
            Self::WorkspaceText => "Workspace number labels in the topbar",
            Self::ArchLogo => "Arch Linux logo in the topbar",
            Self::PowerButton => "Power / exit button icon in the topbar",
            Self::Text => "Primary text, switch knobs, dividers, muted tints",
            Self::TimeText => "Clock text displayed in the topbar",
            Self::Hardware => "Hardware chip numeric values in the topbar",
            Self::Battery => "Battery percentage text in the topbar",
        }
    }
}

#[derive(Clone, Copy)]
struct ThemeColors {
    background: u32,
    accent: u32,
    secondary_accent: u32,
    switch: u32,
    slider: u32,
    cpu: u32,
    memory: u32,
    disk: u32,
    power: u32,
    success: u32,
    danger: u32,
    clock: u32,
    audio: u32,
    bluetooth: u32,
    updates: u32,
    quickfiles: u32,
    wifi_text: u32,
    wifi_icon: u32,
    highlight: u32,
    workspace_text: u32,
    arch_logo: u32,
    power_button: u32,
    text: u32,
    time_text: u32,
    hardware: u32,
    battery: u32,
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

static THEME_COLORS: OnceLock<RwLock<ThemeColors>> = OnceLock::new();

fn colors_lock() -> &'static RwLock<ThemeColors> {
    THEME_COLORS.get_or_init(|| RwLock::new(ThemeColors::default()))
}

fn colors() -> ThemeColors {
    colors_lock()
        .read()
        .map(|g| *g)
        .unwrap_or_default()
}

pub fn format_hex_rgb(rgba: u32) -> String {
    format!("#{:06x}", rgba >> 8)
}

pub fn get_color(key: ColorKey) -> u32 {
    let c = colors();
    match key {
        ColorKey::Background => c.background,
        ColorKey::Accent => c.accent,
        ColorKey::SecondaryAccent => c.secondary_accent,
        ColorKey::Switch => c.switch,
        ColorKey::Slider => c.slider,
        ColorKey::Cpu => c.cpu,
        ColorKey::Memory => c.memory,
        ColorKey::Disk => c.disk,
        ColorKey::Power => c.power,
        ColorKey::Success => c.success,
        ColorKey::Danger => c.danger,
        ColorKey::Clock => c.clock,
        ColorKey::Audio => c.audio,
        ColorKey::Bluetooth => c.bluetooth,
        ColorKey::Updates => c.updates,
        ColorKey::Quickfiles => c.quickfiles,
        ColorKey::WifiText => c.wifi_text,
        ColorKey::WifiIcon => c.wifi_icon,
        ColorKey::Highlight => c.highlight,
        ColorKey::WorkspaceText => c.workspace_text,
        ColorKey::ArchLogo => c.arch_logo,
        ColorKey::PowerButton => c.power_button,
        ColorKey::Text => c.text,
        ColorKey::TimeText => c.time_text,
        ColorKey::Hardware => c.hardware,
        ColorKey::Battery => c.battery,
    }
}

pub fn couple_to_accent(key: ColorKey) {
    if let Ok(mut c) = colors_lock().write() {
        let accent = c.accent;
        match key {
            ColorKey::Background | ColorKey::Accent => {}
            ColorKey::SecondaryAccent => c.secondary_accent = accent,
            ColorKey::Switch => c.switch = accent,
            ColorKey::Slider => c.slider = accent,
            ColorKey::Cpu => c.cpu = accent,
            ColorKey::Memory => c.memory = accent,
            ColorKey::Disk => c.disk = accent,
            ColorKey::Power => c.power = accent,
            ColorKey::Success => c.success = accent,
            ColorKey::Danger => c.danger = accent,
            ColorKey::Clock => c.clock = accent,
            ColorKey::Audio => c.audio = accent,
            ColorKey::Bluetooth => c.bluetooth = accent,
            ColorKey::Updates => c.updates = accent,
            ColorKey::Quickfiles => c.quickfiles = accent,
            ColorKey::WifiText => c.wifi_text = accent,
            ColorKey::WifiIcon => c.wifi_icon = accent,
            ColorKey::Highlight => c.highlight = accent,
            ColorKey::WorkspaceText => c.workspace_text = accent,
            ColorKey::ArchLogo => c.arch_logo = accent,
            ColorKey::PowerButton => c.power_button = accent,
            ColorKey::Text => c.text = accent,
            ColorKey::TimeText => c.time_text = accent,
            ColorKey::Hardware => c.hardware = accent,
            ColorKey::Battery => c.battery = accent,
        }
    }
}

pub fn set_color(key: ColorKey, rgba: u32) {
    if let Ok(mut c) = colors_lock().write() {
        match key {
            ColorKey::Background => c.background = rgba,
            ColorKey::Accent => {
                let prev = c.accent;
                c.accent = rgba;
                if c.secondary_accent == prev {
                    c.secondary_accent = rgba;
                }
                if c.switch == prev {
                    c.switch = rgba;
                }
                if c.slider == prev {
                    c.slider = rgba;
                }
                if c.cpu == prev {
                    c.cpu = rgba;
                }
                if c.audio == prev {
                    c.audio = rgba;
                }
                if c.bluetooth == prev {
                    c.bluetooth = rgba;
                }
                if c.updates == prev {
                    c.updates = rgba;
                }
                if c.quickfiles == prev {
                    c.quickfiles = rgba;
                }
                if c.memory == prev {
                    c.memory = rgba;
                }
                if c.clock == prev {
                    c.clock = rgba;
                }
                if c.disk == prev {
                    c.disk = rgba;
                }
                if c.power == prev {
                    c.power = rgba;
                }
                if c.success == prev {
                    c.success = rgba;
                }
                if c.danger == prev {
                    c.danger = rgba;
                }
                if c.wifi_text == prev {
                    c.wifi_text = rgba;
                }
                if c.wifi_icon == prev {
                    c.wifi_icon = rgba;
                }
                if c.highlight == prev {
                    c.highlight = rgba;
                }
                if c.workspace_text == prev {
                    c.workspace_text = rgba;
                }
                if c.arch_logo == prev {
                    c.arch_logo = rgba;
                }
                if c.power_button == prev {
                    c.power_button = rgba;
                }
                if c.text == prev {
                    c.text = rgba;
                }
                if c.time_text == prev {
                    c.time_text = rgba;
                }
                if c.hardware == prev {
                    c.hardware = rgba;
                }
                if c.battery == prev {
                    c.battery = rgba;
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
            ColorKey::Switch => c.switch = rgba,
            ColorKey::Slider => c.slider = rgba,
            ColorKey::Cpu => c.cpu = rgba,
            ColorKey::Memory => c.memory = rgba,
            ColorKey::Disk => c.disk = rgba,
            ColorKey::Power => c.power = rgba,
            ColorKey::Success => c.success = rgba,
            ColorKey::Danger => c.danger = rgba,
            ColorKey::Clock => c.clock = rgba,
            ColorKey::Audio => c.audio = rgba,
            ColorKey::Bluetooth => c.bluetooth = rgba,
            ColorKey::Updates => c.updates = rgba,
            ColorKey::Quickfiles => c.quickfiles = rgba,
            ColorKey::WifiText => c.wifi_text = rgba,
            ColorKey::WifiIcon => c.wifi_icon = rgba,
            ColorKey::Highlight => c.highlight = rgba,
            ColorKey::WorkspaceText => c.workspace_text = rgba,
            ColorKey::ArchLogo => c.arch_logo = rgba,
            ColorKey::PowerButton => c.power_button = rgba,
            ColorKey::Text => c.text = rgba,
            ColorKey::TimeText => c.time_text = rgba,
            ColorKey::Hardware => c.hardware = rgba,
            ColorKey::Battery => c.battery = rgba,
        }
    }
}

/// Accent hue rotation speed in degrees per second (0.0 = disabled).
static ROTATE_ACCENT_HUE_SPEED_BITS: AtomicU32 = AtomicU32::new(0);

pub fn rotate_accent_hue_speed() -> f32 {
    f32::from_bits(ROTATE_ACCENT_HUE_SPEED_BITS.load(Ordering::Relaxed))
}

pub fn set_rotate_accent_hue_speed(deg_per_sec: f32) {
    let clamped = deg_per_sec.clamp(0.0, 720.0);
    ROTATE_ACCENT_HUE_SPEED_BITS.store(clamped.to_bits(), Ordering::Relaxed);
}

pub fn rgba_to_hsv(rgba: u32) -> (f32, f32, f32) {
    let r = ((rgba >> 24) & 0xff) as f32 / 255.0;
    let g = ((rgba >> 16) & 0xff) as f32 / 255.0;
    let b = ((rgba >> 8) & 0xff) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta <= 1e-5 {
        0.0
    } else if (max - r).abs() <= 1e-5 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-5 {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let s = if max <= 1e-5 { 0.0 } else { delta / max };
    (h, s, max)
}

pub fn hsv_to_rgba(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    u32::from_be_bytes([r, g, b, 0xff])
}

pub fn rotate_accent_hue_step(degrees: f32) {
    let (h, s, v) = rgba_to_hsv(get_color(ColorKey::Accent));
    let next = hsv_to_rgba(h + degrees, s, v);
    set_color(ColorKey::Accent, next);
}

pub fn save_colors_to_config() -> Result<()> {
    let c = colors();
    let mut cfg = Config::load();
    cfg.background_color = format_hex_rgb(c.background);
    cfg.accent_color = format_hex_rgb(c.accent);
    cfg.secondary_accent_color = format_hex_rgb(c.secondary_accent);
    cfg.rotate_accent_hue_speed = rotate_accent_hue_speed();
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

pub fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            Some(u32::from_be_bytes([r * 17, g * 17, b * 17, 0xff]))
        }
        6 => {
            let rgb = u32::from_str_radix(hex, 16).ok()?;
            Some((rgb << 8) | 0xff)
        }
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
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

pub fn background_color() -> gpui::Rgba {
    gpui::rgba(colors().background)
}

pub fn theme_color() -> gpui::Rgba {
    background_color()
}

pub fn accent_color() -> gpui::Rgba {
    gpui::rgba(colors().accent)
}

pub fn accent_rgb() -> u32 {
    colors().accent >> 8
}

pub fn accent_color_alpha(alpha: u8) -> gpui::Rgba {
    gpui::rgba((colors().accent & 0xffffff00) | alpha as u32)
}

pub fn secondary_accent_color() -> gpui::Rgba {
    gpui::rgba(colors().secondary_accent)
}

pub fn secondary_accent_color_alpha(alpha: u8) -> gpui::Rgba {
    gpui::rgba((colors().secondary_accent & 0xffffff00) | alpha as u32)
}

pub fn switch_color() -> gpui::Rgba {
    gpui::rgba(colors().switch)
}

pub fn switch_color_alpha(alpha: u8) -> gpui::Rgba {
    gpui::rgba((colors().switch & 0xffffff00) | alpha as u32)
}

pub fn slider_color() -> gpui::Rgba {
    gpui::rgba(colors().slider)
}

pub fn cpu_color() -> gpui::Rgba {
    gpui::rgba(colors().cpu)
}

pub fn memory_color() -> gpui::Rgba {
    gpui::rgba(colors().memory)
}

pub fn disk_color() -> gpui::Rgba {
    gpui::rgba(colors().disk)
}

pub fn power_color() -> gpui::Rgba {
    gpui::rgba(colors().power)
}

pub fn success_color() -> gpui::Rgba {
    gpui::rgba(colors().success)
}

pub fn danger_color() -> gpui::Rgba {
    gpui::rgba(colors().danger)
}

pub fn clock_color() -> gpui::Rgba {
    gpui::rgba(colors().clock)
}

pub fn audio_rgb() -> u32 {
    colors().audio >> 8
}

pub fn bluetooth_rgb() -> u32 {
    colors().bluetooth >> 8
}

pub fn updates_rgb() -> u32 {
    colors().updates >> 8
}

pub fn quickfiles_rgb() -> u32 {
    colors().quickfiles >> 8
}

pub fn wifi_text_color() -> gpui::Rgba {
    gpui::rgba(colors().wifi_text)
}

pub fn wifi_icon_rgb() -> u32 {
    colors().wifi_icon >> 8
}

pub fn highlight_color() -> gpui::Rgba {
    gpui::rgba(colors().highlight)
}

pub fn workspace_text_color() -> gpui::Rgba {
    gpui::rgba(colors().workspace_text)
}

pub fn arch_logo_rgb() -> u32 {
    colors().arch_logo >> 8
}

pub fn power_button_color() -> gpui::Rgba {
    gpui::rgba(colors().power_button)
}

pub fn text_color() -> gpui::Rgba {
    gpui::rgba(colors().text)
}

pub fn text_color_alpha(alpha: u8) -> gpui::Rgba {
    gpui::rgba((colors().text & 0xffffff00) | alpha as u32)
}

pub fn color_alpha(key: ColorKey, alpha: u8) -> gpui::Rgba {
    gpui::rgba((get_color(key) & 0xffffff00) | alpha as u32)
}

pub fn time_text_color() -> gpui::Rgba {
    gpui::rgba(colors().time_text)
}

pub fn hardware_color() -> gpui::Rgba {
    gpui::rgba(colors().hardware)
}

pub fn battery_color() -> gpui::Rgba {
    gpui::rgba(colors().battery)
}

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
                "quickfiles".to_string(),
                "updates".to_string(),
                "audio".to_string(),
                "bluetooth".to_string(),
                "battery".to_string(),
                "hardware".to_string(),
                "tray".to_string(),
                "clock".to_string(),
                "theme".to_string(),
                "exit".to_string(),
            ],
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum QuickfilePlace {
    Path(PathBuf),
    Detailed {
        path: PathBuf,
        #[serde(default)]
        icon: Option<String>,
        #[serde(default)]
        name: Option<String>,
    },
}

impl QuickfilePlace {
    pub fn path(&self) -> &PathBuf {
        match self {
            Self::Path(p) | Self::Detailed { path: p, .. } => p,
        }
    }

    pub fn icon(&self) -> Option<&str> {
        match self {
            Self::Path(_) => None,
            Self::Detailed { icon, .. } => icon.as_deref(),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Path(_) => None,
            Self::Detailed { name, .. } => name.as_deref(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct QuickfilesConfig {
    pub downloads: PathBuf,
    pub places: Vec<QuickfilePlace>,
}

impl Default for QuickfilesConfig {
    fn default() -> Self {
        Self {
            downloads: "~/Downloads".into(),
            places: ["~", "~/Downloads", "~/Documents", "~/Pictures"]
                .into_iter()
                .map(|p| QuickfilePlace::Path(PathBuf::from(p)))
                .collect(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub quickfiles: QuickfilesConfig,
    pub auto_hide_delay: u64,
    pub refresh_interval: u64,
    pub show_battery_levels: bool,
    pub show_device_addresses: bool,
    pub window_width: i32,
    pub window_height: i32,
    pub theme: String,
    pub background_color: String,
    pub accent_color: String,
    pub secondary_accent_color: String,
    pub rotate_accent_hue_speed: f32,
    pub colors: ColorsConfig,
    pub enable_bluetooth_functionality: bool,
    pub world_clock_tz: String,
    pub timer_notification_message: String,
    pub timer_sound: String,
    pub layout: LayoutConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            quickfiles: QuickfilesConfig::default(),
            auto_hide_delay: 100,
            refresh_interval: 5000,
            show_battery_levels: true,
            show_device_addresses: true,
            window_width: 300,
            window_height: 400,
            theme: "auto".to_string(),
            background_color: DEFAULT_BACKGROUND_COLOR.to_string(),
            accent_color: DEFAULT_ACCENT_COLOR.to_string(),
            secondary_accent_color: DEFAULT_SECONDARY_ACCENT_COLOR.to_string(),
            rotate_accent_hue_speed: 0.0,
            colors: ColorsConfig::default(),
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