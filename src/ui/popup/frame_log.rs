use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub fn anim_debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("TYBAR_TEST_ANIM").is_some())
}

fn frame_log_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("TYBAR_FRAME_LOG").is_some())
}

struct FrameLogState {
    key: (&'static str, bool),
    start: Instant,
    last: Instant,
    frame: u32,
    finished: bool,
}

pub(crate) fn log_animation_frame(
    base_id: &'static str,
    closing: bool,
    delta: f32,
    travel_ratio: f32,
) {
    if !frame_log_enabled() {
        return;
    }
    use std::io::Write;

    static STATE: OnceLock<Mutex<Option<FrameLogState>>> = OnceLock::new();
    static FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

    let now = Instant::now();
    let key = (base_id, closing);
    let (frame, elapsed_ms, dt_ms, is_new) = {
        let mut guard = STATE.get_or_init(|| Mutex::new(None)).lock().unwrap();
        if delta >= 1.0 && guard.as_ref().is_some_and(|s| s.key == key && s.finished) {
            return;
        }
        let is_new = match guard.as_ref() {
            Some(s) => {
                s.key != key
                    || now.duration_since(s.last).as_millis() > 250
                    || (delta == 0.0 && s.frame > 0)
            }
            None => true,
        };
        if is_new {
            *guard = Some(FrameLogState {
                key,
                start: now,
                last: now,
                frame: 0,
                finished: delta >= 1.0,
            });
            (0u32, 0.0_f64, 0.0_f64, true)
        } else {
            let s = guard.as_mut().unwrap();
            s.frame += 1;
            s.finished = delta >= 1.0;
            let dt = now.duration_since(s.last).as_secs_f64() * 1000.0;
            let elapsed = now.duration_since(s.start).as_secs_f64() * 1000.0;
            s.last = now;
            (s.frame, elapsed, dt, false)
        }
    };

    let mut file_guard = FILE
        .get_or_init(|| {
            let f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/tmp/tybar-frames.log")
                .ok();
            Mutex::new(f)
        })
        .lock()
        .unwrap();

    if let Some(file) = file_guard.as_mut() {
        let phase = if closing { "close" } else { "open" };
        if is_new {
            let _ = writeln!(file, "=== {base_id} {phase} ===");
        }
        let _ = writeln!(
            file,
            "  frame={frame:02} t={elapsed_ms:6.2}ms dt={dt_ms:5.2}ms delta={delta:.3} travel={travel_ratio:.3}"
        );
        let _ = file.flush();
    }
}
