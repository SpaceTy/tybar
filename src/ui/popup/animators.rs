use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{px, size, Context, Window};

use super::animation::{close_ease, macos_swipe_ease, WIDGET_CLOSE_DURATION};
use super::window::PopupCorners;

/// Vsync-locked 120 FPS window-resize animator with rounded-pixel deduplication.
#[derive(Default)]
pub struct ResizeAnimator {
    anim: Option<(f32, f32, f32, f32, Instant)>,
    last_requested: Option<(f32, f32)>,
}

impl ResizeAnimator {
    pub fn tick<T: 'static>(
        &mut self,
        target_w: f32,
        target_h: f32,
        window: &mut Window,
        cx: &Context<T>,
    ) {
        let current = window.viewport_size();
        let cur_w = f32::from(current.width);
        let cur_h = f32::from(current.height);

        let needs_new_anim = match self.anim {
            Some((_, _, to_w, to_h, _)) => {
                (to_w - target_w).abs() > 0.5 || (to_h - target_h).abs() > 0.5
            }
            None => (cur_w - target_w).abs() > 0.5 || (cur_h - target_h).abs() > 0.5,
        };
        if needs_new_anim {
            self.anim = Some((cur_w, cur_h, target_w, target_h, Instant::now()));
        }

        if let Some((from_w, from_h, to_w, to_h, started)) = self.anim {
            let raw_t = started.elapsed().as_secs_f32() / WIDGET_CLOSE_DURATION.as_secs_f32();
            if raw_t >= 1.0 {
                self.resize_if_changed(to_w, to_h, window);
                self.anim = None;
            } else {
                let eased = close_ease(raw_t);
                let w = (from_w + (to_w - from_w) * eased).round();
                let h = (from_h + (to_h - from_h) * eased).round();
                self.resize_if_changed(w, h, window);
                let entity = cx.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(entity));
            }
        }
    }

    fn resize_if_changed(&mut self, w: f32, h: f32, window: &mut Window) {
        if self.last_requested != Some((w, h)) {
            window.resize(size(px(w), px(h)));
            self.last_requested = Some((w, h));
        }
    }
}

/// Combines cached content-size measurement with `ResizeAnimator` so dynamic widgets
/// only re-measure when invalidated and automatically animate to their exact size.
#[derive(Default)]
pub struct DynamicSize {
    cached: Option<(f32, f32)>,
    animator: ResizeAnimator,
}

impl DynamicSize {
    pub fn invalidate(&mut self) {
        self.cached = None;
    }

    /// Computes (or reuses cached) `(content_w, content_h)`, adds `corners.extra_width()`,
    /// and animates the window to the target size unless closing. Returns the target `(w, h)`.
    pub fn sync<T: 'static>(
        &mut self,
        window: &mut Window,
        cx: &Context<T>,
        corners: PopupCorners,
        closing: bool,
        measure: impl FnOnce(&Window) -> (f32, f32),
    ) -> (f32, f32) {
        let (target_w, target_h) = *self.cached.get_or_insert_with(|| {
            let (content_w, content_h) = measure(window);
            (content_w + corners.extra_width(), content_h)
        });
        if !closing {
            self.animator.tick(target_w, target_h, window, cx);
        }
        (target_w, target_h)
    }
}

/// Vsync-locked 120 FPS scalar `0.0..=1.0` animator using `macos_swipe_ease` when opening
/// and `close_ease` when closing.
pub struct ProgressAnimator {
    value: f32,
    anim: Option<(f32, f32, Instant, Duration, bool)>,
}

impl Default for ProgressAnimator {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl ProgressAnimator {
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            anim: None,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn is_animating(&self) -> bool {
        self.anim.is_some()
    }

    pub fn animate_to<T: 'static>(
        &mut self,
        target: f32,
        duration: Duration,
        opening: bool,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if (target - self.value).abs() < 0.001 {
            self.value = target;
            self.anim = None;
            cx.notify();
            return;
        }
        self.anim = Some((self.value, target, Instant::now(), duration, opening));
        let entity = cx.entity_id();
        window.on_next_frame(move |_, cx| cx.notify(entity));
        cx.notify();
    }

    /// Advances the animation on the current frame and schedules the next vsync tick
    /// if not yet finished. Returns `Some((raw_t, opening, done))` when active.
    pub fn tick<T: 'static>(
        &mut self,
        window: &mut Window,
        cx: &Context<T>,
    ) -> Option<(f32, bool, bool)> {
        let (start, target, started, duration, opening) = self.anim?;
        let raw_t = (started.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
        let eased = if opening {
            macos_swipe_ease(raw_t)
        } else {
            close_ease(raw_t)
        };
        let done = raw_t >= 1.0;
        self.value = if done {
            target
        } else {
            start + (target - start) * eased
        };
        if done {
            self.anim = None;
        } else {
            let entity = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(entity));
        }
        Some((raw_t, opening, done))
    }
}

/// Coalesces high-frequency slider drags so at most one background command runs at a time,
/// always applying the newest value as soon as the previous command finishes.
#[derive(Clone)]
pub struct SliderCoalescer {
    pending: Arc<AtomicI32>,
    running: Arc<AtomicBool>,
}

impl Default for SliderCoalescer {
    fn default() -> Self {
        Self::new()
    }
}

impl SliderCoalescer {
    pub fn new() -> Self {
        Self {
            pending: Arc::new(AtomicI32::new(-1)),
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn schedule<T: 'static>(
        &self,
        target: i32,
        cx: &Context<T>,
        apply: impl Fn(i32) + Send + 'static,
    ) {
        self.pending.store(target, Ordering::Release);
        if self
            .running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let pending = self.pending.clone();
            let running = self.running.clone();
            cx.background_executor()
                .spawn(async move {
                    loop {
                        let val = pending.swap(-1, Ordering::AcqRel);
                        if val < 0 {
                            running.store(false, Ordering::Release);
                            if pending.load(Ordering::Acquire) >= 0
                                && running
                                    .compare_exchange(
                                        false,
                                        true,
                                        Ordering::AcqRel,
                                        Ordering::Acquire,
                                    )
                                    .is_ok()
                            {
                                continue;
                            }
                            break;
                        }
                        apply(val);
                    }
                })
                .detach();
        }
    }
}
