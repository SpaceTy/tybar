use std::f32::consts::PI;
use std::fs;
use std::io::{BufRead, BufReader};
use std::sync::Arc;

use gpui::{point, px, rgb, PathBuilder, Window};

pub const HISTORY_LEN: usize = 30;

#[derive(Debug, Clone, Default)]
pub struct HardwareSnapshot {
    pub cpu_pct: u32,
    pub mem_pct: u32,
    pub disk_pct: u32,
    pub power_watts: String,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareHistory {
    pub cpu: Arc<Vec<f32>>,
    pub mem: Arc<Vec<f32>>,
    pub power: Arc<Vec<f32>>,
}

impl HardwareHistory {
    pub fn push(&mut self, cpu_pct: u32, mem_pct: u32, power_watts: &str) {
        let cpu = (cpu_pct.min(100) as f32) / 100.0;
        let mem = (mem_pct.min(100) as f32) / 100.0;
        let power = parse_power_ratio(power_watts);
        push_capped(Arc::make_mut(&mut self.cpu), cpu, HISTORY_LEN);
        push_capped(Arc::make_mut(&mut self.mem), mem, HISTORY_LEN);
        push_capped(Arc::make_mut(&mut self.power), power, HISTORY_LEN);
    }
}

pub(super) fn push_capped(buf: &mut Vec<f32>, val: f32, max_len: usize) {
    buf.push(val);
    if buf.len() > max_len {
        buf.remove(0);
    }
}

pub(super) fn parse_power_ratio(power_watts: &str) -> f32 {
    power_watts
        .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
        .parse::<f32>()
        .map(|w| (w / 45.0).clamp(0.0, 1.0))
        .unwrap_or(0.0)
}

#[derive(Debug, Clone, Default)]
pub(super) struct ExtraHardwareInfo {
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub disk_used_gb: f32,
    pub disk_total_gb: f32,
    pub core_count: usize,
}

pub(super) fn read_core_times() -> Vec<(u64, u64)> {
    let Ok(file) = fs::File::open("/proc/stat") else {
        return Vec::new();
    };
    let mut reader = BufReader::new(file);
    let mut line = String::with_capacity(128);
    let mut cores = Vec::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        if name == "cpu" {
            continue;
        }
        if !name.starts_with("cpu") {
            break;
        }
        let (mut total, mut idle, mut count) = (0u64, 0u64, 0usize);
        for tok in parts {
            if let Ok(n) = tok.parse::<u64>() {
                if count == 3 || count == 4 {
                    idle = idle.saturating_add(n);
                }
                total = total.saturating_add(n);
                count += 1;
            }
        }
        if count >= 4 {
            cores.push((total, idle));
        }
    }
    cores
}

pub(super) fn read_extra_info(core_count: usize) -> ExtraHardwareInfo {
    let mut info = ExtraHardwareInfo {
        core_count,
        ..Default::default()
    };
    if let Ok(file) = fs::File::open("/proc/meminfo") {
        let mut reader = BufReader::new(file);
        let mut line = String::with_capacity(64);
        let (mut total_kb, mut avail_kb) = (0.0_f32, 0.0_f32);
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
            }
            if total_kb > 0.0 && avail_kb > 0.0 {
                break;
            }
        }
        info.mem_total_gb = total_kb / (1024.0 * 1024.0);
        info.mem_used_gb = (total_kb - avail_kb).max(0.0) / (1024.0 * 1024.0);
    }
    let (used_b, total_b, _) = crate::sysmon::read_root_disk_stats();
    info.disk_total_gb = (total_b as f64 / 1_073_741_824.0) as f32;
    info.disk_used_gb = (used_b as f64 / 1_073_741_824.0) as f32;
    info
}

pub(super) fn core_color(index: usize) -> gpui::Rgba {
    const PALETTE: [u32; 8] = [
        0x89b4fa, 0xcba6f7, 0x94e2d5, 0xf9e2af, 0xf38ba8, 0xa6e3a1, 0xfab387, 0x74c7ec,
    ];
    rgb(PALETTE[index % PALETTE.len()])
}

pub(super) fn draw_ring_arc(
    center: gpui::Point<gpui::Pixels>,
    radius: f32,
    start_angle: f32,
    sweep: f32,
    stroke: f32,
    color: gpui::Rgba,
    window: &mut Window,
) {
    let segments = 36usize;
    if sweep <= 0.0 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(stroke));
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let angle = start_angle + sweep * t;
        let p = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if i == 0 {
            builder.move_to(p);
        } else {
            builder.line_to(p);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

pub(super) fn draw_radial_history(
    center: gpui::Point<gpui::Pixels>,
    outer_radius: f32,
    history: &[f32],
    accent: gpui::Rgba,
    window: &mut Window,
) {
    let len = history.len();
    if len < 2 {
        return;
    }
    let inner_r = outer_radius - 3.5;
    let denom = (len - 1).max(1) as f32;
    const BUCKETS: usize = 4;
    let mut builders: [Option<PathBuilder>; BUCKETS] = [None, None, None, None];
    for i in 1..len {
        let age_prev = (len - 1 - (i - 1)) as f32 / denom;
        let age_curr = (len - 1 - i) as f32 / denom;
        let r_prev = inner_r * (1.0 - age_prev * 0.88);
        let r_curr = inner_r * (1.0 - age_curr * 0.88);
        let a_prev = -PI / 2.0 + 2.0 * PI * history[i - 1].clamp(0.0, 1.0);
        let a_curr = -PI / 2.0 + 2.0 * PI * history[i].clamp(0.0, 1.0);
        let p0 = point(center.x + px(r_prev * a_prev.cos()), center.y + px(r_prev * a_prev.sin()));
        let p1 = point(center.x + px(r_curr * a_curr.cos()), center.y + px(r_curr * a_curr.sin()));
        let bucket = ((age_curr * BUCKETS as f32) as usize).min(BUCKETS - 1);
        let builder = builders[bucket].get_or_insert_with(|| PathBuilder::stroke(px(1.25)));
        builder.move_to(p0);
        builder.line_to(p1);
    }
    for (bucket, maybe_builder) in builders.into_iter().enumerate() {
        if let Some(builder) = maybe_builder {
            if let Ok(path) = builder.build() {
                let mid_age = (bucket as f32 + 0.5) / BUCKETS as f32;
                let mut seg_color = accent;
                seg_color.a = (1.0 - mid_age * 0.72).clamp(0.18, 0.9);
                window.paint_path(path, seg_color);
            }
        }
    }
}
