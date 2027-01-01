use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::color_key::ColorKey;
use super::theme::{get_color, set_color};

/// Whether the topbar system tray group shows its corner-only outline.
static TRAY_OUTLINE_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn tray_outline_enabled() -> bool {
    TRAY_OUTLINE_ENABLED.load(Ordering::Relaxed)
}

pub fn set_tray_outline_enabled(enabled: bool) {
    TRAY_OUTLINE_ENABLED.store(enabled, Ordering::Relaxed);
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

pub fn format_hex_rgb(rgba: u32) -> String {
    format!("#{:06x}", rgba >> 8)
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
