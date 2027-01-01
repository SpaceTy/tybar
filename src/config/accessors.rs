use super::color_key::ColorKey;
use super::theme::{colors, get_color};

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
