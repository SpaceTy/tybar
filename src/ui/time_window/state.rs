use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub const TIME_WIDGET_WIDTH: f32 = 256.0;
pub const TIME_PADDING: f32 = 12.0;
pub const TIME_GAP: f32 = 8.0;
pub const TIME_DIVIDER_HEIGHT: f32 = 1.0;
pub const TIME_DIAL_SIZE: f32 = 136.0;
pub const TIME_TIMER_CONTROLS_HEIGHT: f32 = 26.0;
pub const TIME_TIMER_SECTION_HEIGHT: f32 = TIME_DIAL_SIZE + TIME_GAP + TIME_TIMER_CONTROLS_HEIGHT;
pub const TIME_WORLD_HEADER_HEIGHT: f32 = 20.0;
pub const TIME_WORLD_DISPLAY_HEIGHT: f32 = 44.0;
pub const TIME_PICKER_SEARCH_HEIGHT: f32 = 28.0;
pub const TIME_PICKER_ROW_HEIGHT: f32 = 28.0;
pub const TIME_PICKER_MAX_ROWS: usize = 5;
pub(super) const SECS_PER_ROTATION: f32 = 15.0 * 60.0;

pub const WORLD_CLOCK_REGIONS: &[(&str, &str)] = &[
    ("New York", "America/New_York"),
    ("San Francisco", "America/Los_Angeles"),
    ("Toronto", "America/Toronto"),
    ("São Paulo", "America/Sao_Paulo"),
    ("London", "Europe/London"),
    ("Paris", "Europe/Paris"),
    ("Berlin", "Europe/Berlin"),
    ("UTC", "UTC"),
    ("Dubai", "Asia/Dubai"),
    ("Mumbai", "Asia/Kolkata"),
    ("Singapore", "Asia/Singapore"),
    ("Hong Kong", "Asia/Hong_Kong"),
    ("Tokyo", "Asia/Tokyo"),
    ("Seoul", "Asia/Seoul"),
    ("Sydney", "Australia/Sydney"),
];

#[derive(Debug, Clone)]
pub struct TimerState {
    pub total_secs: u64,
    pub remaining_secs: u64,
    pub running: bool,
    pub finished: bool,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            total_secs: 300,
            remaining_secs: 300,
            running: false,
            finished: false,
        }
    }
}

impl TimerState {
    pub fn set_duration(&mut self, secs: u64) {
        self.total_secs = secs;
        self.remaining_secs = secs;
        self.running = false;
        self.finished = false;
    }

    pub fn toggle_running(&mut self) {
        if self.finished || self.remaining_secs == 0 {
            self.remaining_secs = self.total_secs;
            self.finished = false;
            self.running = true;
        } else {
            self.running = !self.running;
        }
    }

    pub fn reset(&mut self) {
        self.remaining_secs = self.total_secs;
        self.running = false;
        self.finished = false;
    }

    pub fn tick(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if self.remaining_secs > 1 {
            self.remaining_secs -= 1;
            false
        } else {
            self.remaining_secs = 0;
            self.running = false;
            self.finished = true;
            true
        }
    }

    pub fn formatted(&self) -> String {
        format_duration(self.remaining_secs)
    }
}

pub fn format_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn region_label(tz: &str) -> String {
    for (name, id) in WORLD_CLOCK_REGIONS {
        if *id == tz {
            return (*name).to_string();
        }
    }
    tz.rsplit('/').next().unwrap_or(tz).replace('_', " ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldClockReading {
    pub time: String,
    pub meta: String,
}

pub fn read_world_clock(tz: &str) -> WorldClockReading {
    let (time, meta) = crate::sysmon::read_world_clock(tz);
    WorldClockReading { time, meta }
}

pub fn spawn_timer_sound_loop(sound: &str) -> Option<std::process::Child> {
    use std::os::unix::process::CommandExt;

    let sound_path = sound.trim();
    if sound_path.is_empty() {
        return None;
    }
    let script = "while true; do \
                    if command -v pw-play >/dev/null 2>&1; then pw-play \"$1\"; \
                    elif command -v paplay >/dev/null 2>&1; then paplay \"$1\"; \
                    elif command -v aplay >/dev/null 2>&1; then aplay \"$1\"; \
                    else break; fi; \
                    sleep 0.6; \
                  done";
    Command::new("sh")
        .args(["-c", script, "_", sound_path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()
}

pub fn stop_timer_sound(sound_child: &Arc<Mutex<Option<std::process::Child>>>) {
    if let Ok(mut guard) = sound_child.lock() {
        if let Some(mut child) = guard.take() {
            let pgid = format!("-{}", child.id());
            let _ = Command::new("kill")
                .args(["-TERM", "--", &pgid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
        }
    }
}

pub fn filtered_regions(query: &str) -> Vec<(&'static str, &'static str)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return WORLD_CLOCK_REGIONS.to_vec();
    }
    WORLD_CLOCK_REGIONS
        .iter()
        .copied()
        .filter(|(name, id)| name.to_lowercase().contains(&q) || id.to_lowercase().contains(&q))
        .collect()
}

pub fn time_widget_height(picker_open: bool, visible_rows: usize) -> f32 {
    let base = TIME_PADDING * 2.0
        + TIME_TIMER_SECTION_HEIGHT
        + TIME_GAP
        + TIME_DIVIDER_HEIGHT
        + TIME_GAP
        + TIME_WORLD_HEADER_HEIGHT
        + TIME_GAP
        + TIME_WORLD_DISPLAY_HEIGHT;
    if !picker_open {
        return base.round();
    }
    let rows = visible_rows.max(1).min(TIME_PICKER_MAX_ROWS) as f32;
    let picker = TIME_GAP + TIME_PICKER_SEARCH_HEIGHT + TIME_GAP + rows * TIME_PICKER_ROW_HEIGHT;
    (base + picker).round()
}
