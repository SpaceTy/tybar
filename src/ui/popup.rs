use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::prelude::*;
use gpui::{
    div, point, px, rgba, size, svg, AnimationExt, App, Bounds, ClickEvent, Context,
    FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Size, Subscription,
    Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions,
};

use crate::ui::{
    close_ease, finish_swipe_close, macos_swipe_ease, update_swipe_close_drag,
    wrap_widget_animation_with_popup_corners, WIDGET_CLOSE_DURATION,
};

pub const CORNER_FILLET_SIZE: f32 = 36.0;

/// Which concave top-corner fillets a popup window renders.
/// Using an explicit enum prevents accidentally hiding the wrong corner on
/// left-anchored vs right-anchored widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupCorners {
    /// Floating away from screen edges: concave fillets on both sides, rounded bottom corners.
    Both,
    /// Flush against the left screen edge: right concave fillet only, rounded bottom-right.
    FlushLeft,
    /// Flush against the right screen edge: left concave fillet only, rounded bottom-left.
    FlushRight,
}

impl PopupCorners {
    pub const fn from_flush_right(flush_right: bool) -> Self {
        if flush_right {
            Self::FlushRight
        } else {
            Self::Both
        }
    }

    pub const fn from_flush_left(flush_left: bool) -> Self {
        if flush_left {
            Self::FlushLeft
        } else {
            Self::Both
        }
    }

    pub const fn show_left(self) -> bool {
        !matches!(self, Self::FlushLeft)
    }

    pub const fn show_right(self) -> bool {
        !matches!(self, Self::FlushRight)
    }

    /// Extra horizontal window width reserved for visible 36px concave corner fillets.
    pub const fn extra_width(self) -> f32 {
        match self {
            Self::Both => CORNER_FILLET_SIZE * 2.0,
            Self::FlushLeft | Self::FlushRight => CORNER_FILLET_SIZE,
        }
    }

    /// Applies matching bottom corner rounding to a popup's root body element.
    pub fn apply_bottom_rounding<E: Styled>(self, el: E) -> E {
        match self {
            Self::Both => el.rounded_b(px(12.)),
            Self::FlushLeft => el.rounded_br(px(12.)),
            Self::FlushRight => el.rounded_bl(px(12.)),
        }
    }
}

/// Computes `(right_margin, corners)` to center a popup under a right-anchored bar pill.
pub fn right_aligned_placement(right_distance: f32, content_width: f32) -> (f32, PopupCorners) {
    let raw = right_distance - (content_width + PopupCorners::Both.extra_width()) / 2.0;
    (raw.max(0.0).round(), PopupCorners::from_flush_right(raw <= 0.0))
}

/// Computes `(left_margin, corners)` to center a popup under a left-anchored bar pill.
pub fn left_aligned_placement(click_x: f32, content_width: f32) -> (f32, PopupCorners) {
    let raw = click_x - (content_width + PopupCorners::Both.extra_width()) / 2.0;
    (raw.max(0.0).round(), PopupCorners::from_flush_left(raw <= 0.0))
}

#[derive(Debug, Clone, Copy)]
pub enum PopupHorizontal {
    Right { margin: f32 },
    Left { margin: f32 },
    Center,
}

pub struct PopupWindowSpec<'a> {
    pub namespace: &'a str,
    pub app_id: &'a str,
    pub content_width: f32,
    pub height: f32,
    pub corners: PopupCorners,
    pub horizontal: PopupHorizontal,
    pub layer: Layer,
    pub is_resizable: bool,
}

/// Single source of truth for popup `WindowOptions`.
/// Guarantees transparent background, exact fillet width, Wayland layer-shell / X11
/// positioning, and disabled GPUI frame-rate throttling so animations stay at 120 FPS.
pub fn build_popup_window_options(cx: &App, spec: PopupWindowSpec<'_>) -> WindowOptions {
    let width = px(spec.content_width + spec.corners.extra_width());
    let height = px(spec.height.round());
    let window_size = Size { width, height };
    let app_id = Some(spec.app_id.to_string());

    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let (anchor, margin) = match spec.horizontal {
            PopupHorizontal::Right { margin } => (
                Anchor::TOP | Anchor::RIGHT,
                (px(0.), px(margin.max(0.0)), px(0.), px(0.)),
            ),
            PopupHorizontal::Left { margin } => (
                Anchor::TOP | Anchor::LEFT,
                (px(0.), px(0.), px(0.), px(margin.max(0.0))),
            ),
            PopupHorizontal::Center => (Anchor::TOP, (px(0.), px(0.), px(0.), px(0.))),
        };

        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: window_size,
            })),
            app_id,
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: spec.namespace.to_string(),
                layer: spec.layer,
                anchor,
                exclusive_zone: Some(px(0.)),
                margin: Some(margin),
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                ..Default::default()
            }),
            focus: true,
            show: true,
            is_resizable: spec.is_resizable,
            is_movable: false,
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            thermal_frame_interval: None,
            ..Default::default()
        }
    } else {
        let display = cx
            .primary_display()
            .or_else(|| cx.displays().into_iter().next());
        let origin = match (display, spec.horizontal) {
            (Some(display), PopupHorizontal::Right { margin }) => {
                let bounds = display.visible_bounds();
                point(bounds.right() - width - px(margin.max(0.0)), bounds.top())
            }
            (Some(display), PopupHorizontal::Left { margin }) => {
                let bounds = display.visible_bounds();
                point(bounds.left() + px(margin.max(0.0)), bounds.top())
            }
            (Some(display), PopupHorizontal::Center) => {
                let bounds = display.bounds();
                point(
                    bounds.origin.x + (bounds.size.width - width) / 2.0,
                    bounds.origin.y + px(36.0),
                )
            }
            (None, PopupHorizontal::Right { margin })
            | (None, PopupHorizontal::Left { margin }) => point(px(margin.max(0.0)), px(0.)),
            (None, PopupHorizontal::Center) => point(px(100.), px(36.0)),
        };

        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin,
                size: window_size,
            })),
            app_id,
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            focus: true,
            show: true,
            is_resizable: spec.is_resizable,
            is_movable: false,
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            thermal_frame_interval: None,
            ..Default::default()
        }
    }
}

/// Shared lifecycle, auto-close on unfocus, close animation, and swipe-up-to-close
/// controller for every popup widget.
///
/// Centralizing this eliminates the recurring mistakes of forgetting `on_mouse_up_out`,
/// `pressed_button` checks, `mouse_down` unfocus grace periods, or corner-fillet alignment.
pub struct PopupLifecycle {
    pub corners: PopupCorners,
    mouse_down: bool,
    swipe_start_y: Option<f32>,
    swipe_ignore: bool,
    was_active: bool,
    close_on_unfocus: bool,
    close_started: Option<Instant>,
    preparing: bool,
    hidden: Option<std::rc::Rc<std::cell::Cell<bool>>>,
}

impl PopupLifecycle {
    pub fn new(window: &Window, corners: PopupCorners) -> Self {
        Self {
            corners,
            mouse_down: false,
            swipe_start_y: None,
            swipe_ignore: false,
            was_active: window.is_window_active(),
            close_on_unfocus: true,
            close_started: None,
            preparing: false,
            hidden: None,
        }
    }

    /// GPUI lays out the root before Wayland configures the surface. Paint the
    /// content transparently through the first presentation, then mount the
    /// animation on the following frame so setup cannot consume its duration.
    pub fn prepare_open<V: 'static>(
        &mut self,
        window: &Window,
        cx: &Context<V>,
        popup: fn(&mut V) -> &mut Self,
    ) {
        if !matches!(super::get_swipe_state(), super::SwipeState::Idle) {
            return;
        }
        self.preparing = true;
        let view = cx.weak_entity();
        window.on_next_frame(move |window, _| {
            // Let the compositor acknowledge the first buffer before starting.
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        let state = popup(view);
                        state.preparing = false;
                        if !state.is_closing() {
                            cx.notify();
                        }
                    });
                });
            });
        });
    }

    /// Populate the atlas and prepare a fresh unmapped surface before the
    /// launcher becomes available. Do not steal focus during startup.
    pub fn prewarm(window: &Window, ready: futures::channel::oneshot::Sender<()>) {
        window.set_input_region(Some(&[]));
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, _| {
                    if window.set_layer_popup_visible(false) {
                        let _ = ready.send(());
                    } else {
                        window.remove_window();
                    }
                });
            });
        });
    }

    pub fn retained(mut self, hidden: bool) -> Self {
        self.hidden = Some(std::rc::Rc::new(std::cell::Cell::new(hidden)));
        self
    }

    pub fn with_close_on_unfocus(mut self, close_on_unfocus: bool) -> Self {
        self.close_on_unfocus = close_on_unfocus;
        self
    }

    pub fn set_close_on_unfocus(&mut self, value: bool) {
        self.close_on_unfocus = value;
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden.as_ref().is_some_and(|hidden| hidden.get())
    }

    pub fn is_closing(&self) -> bool {
        self.close_started.is_some() || self.is_hidden()
    }

    pub fn ignore_swipe(&mut self) {
        self.swipe_ignore = true;
    }

    pub fn cancel_swipe(&mut self) {
        self.swipe_start_y = None;
    }

    pub fn set_mouse_down(&mut self, down: bool) {
        self.mouse_down = down;
    }

    /// Returns true if the pointer moved less than `threshold_px` vertically since `on_pointer_down`.
    pub fn is_tap(&self, end_y: f32, threshold_px: f32) -> bool {
        self.swipe_start_y
            .map(|start_y| (start_y - end_y).abs() < threshold_px)
            .unwrap_or(false)
    }

    /// Subscribes to window activation changes so the popup closes smoothly when
    /// focus leaves (while tolerating brief focus blips during an active mouse click).
    pub fn observe_activation<T: 'static + gpui::Render>(
        window: &mut Window,
        cx: &mut Context<T>,
        get_popup: fn(&mut T) -> &mut PopupLifecycle,
    ) -> Subscription {
        cx.observe_window_activation(window, move |this, window, cx| {
            let popup = get_popup(this);
            if window.is_window_active() {
                popup.was_active = true;
                return;
            }
            if !popup.was_active || !popup.close_on_unfocus {
                return;
            }
            if cx.has_active_or_platform_drag() {
                cx.spawn_in(window, async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                        let should_stop = match this.update_in(cx, |this, window, cx| {
                            if window.is_window_active() {
                                return true;
                            }
                            if cx.has_active_or_platform_drag() {
                                return false;
                            }
                            get_popup(this).start_close(window, cx);
                            true
                        }) {
                            Ok(stop) => stop,
                            Err(_) => true,
                        };
                        if should_stop {
                            break;
                        }
                    }
                })
                .detach();
                return;
            }
            if !popup.mouse_down {
                popup.start_close(window, cx);
                return;
            }

            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..10 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let should_stop = match this.update_in(cx, |this, window, cx| {
                        let popup = get_popup(this);
                        if window.is_window_active() {
                            return true;
                        }
                        if !popup.mouse_down {
                            popup.start_close(window, cx);
                            return true;
                        }
                        false
                    }) {
                        Ok(stop) => stop,
                        Err(_) => true,
                    };
                    if should_stop {
                        break;
                    }
                }
            })
            .detach();
        })
    }

    /// Close normally, or clear a retained surface and release all input.
    pub fn start_close<T: 'static + gpui::Render>(&mut self, window: &mut Window, cx: &mut Context<T>) {
        if self.is_closing() {
            return;
        }
        self.close_started = Some(Instant::now());
        let hidden = self.hidden.clone();
        let finish = move |window: &mut Window, cx: &mut Context<T>| {
            if let Some(hidden) = hidden {
                if window.set_layer_popup_visible(false) {
                    hidden.set(true);
                    cx.notify();
                    return;
                }
            }
            window.remove_window();
        };
        if self.preparing {
            finish(window, cx);
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(WIDGET_CLOSE_DURATION).await;
            // A rapid reopen replaces the root. Its predecessor must never
            // hide the new session when this close deadline expires.
            let _ = view.update_in(cx, |_, window, cx| {
                if window.root::<T>().flatten().is_some_and(|root| root.entity_id() == cx.entity_id()) {
                    finish(window, cx);
                }
            });
        })
        .detach();
    }

    pub fn on_pointer_down(&mut self, y: f32) {
        self.mouse_down = true;
        self.swipe_start_y = Some(y);
        self.swipe_ignore = false;
    }

    /// Updates live 1:1 swipe-up-to-close tracking; notifies `cx` if the gesture is active.
    pub fn on_pointer_move<T: 'static + gpui::Render>(
        &mut self,
        event: &MouseMoveEvent,
        widget_height: f32,
        cx: &mut Context<T>,
    ) {
        if cx.has_active_or_platform_drag() {
            self.swipe_ignore = true;
            return;
        }
        if !self.mouse_down || self.swipe_ignore || event.pressed_button != Some(MouseButton::Left)
        {
            return;
        }
        let Some(start_y) = self.swipe_start_y else {
            return;
        };
        if update_swipe_close_drag(start_y, event.position.y.as_f32(), widget_height) {
            cx.notify();
        }
    }

    /// Completes a swipe-up gesture on `on_mouse_up` or `on_mouse_up_out`.
    pub fn on_pointer_up<T: 'static + gpui::Render>(
        &mut self,
        y: f32,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        self.mouse_down = false;
        let Some(start_y) = self.swipe_start_y.take() else {
            self.swipe_ignore = false;
            return;
        };
        let ignored = self.swipe_ignore || cx.has_active_or_platform_drag();
        self.swipe_ignore = false;
        if ignored {
            return;
        }
        if finish_swipe_close(start_y, y) {
            self.start_close(window, cx);
        } else {
            cx.notify();
        }
    }

    /// Attaches all four required swipe-up-to-close pointer handlers (`on_mouse_down`,
    /// `on_mouse_move`, `on_mouse_up`, `on_mouse_up_out`) to a popup's root body element.
    pub fn attach_swipe_handlers<T: 'static + gpui::Render>(
        el: gpui::Stateful<gpui::Div>,
        cx: &mut Context<T>,
        get_popup: fn(&mut T) -> &mut PopupLifecycle,
    ) -> gpui::Stateful<gpui::Div> {
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _window, _cx| {
                get_popup(this).on_pointer_down(event.position.y.as_f32());
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
            let h = window.viewport_size().height.as_f32();
            get_popup(this).on_pointer_move(event, h, cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                get_popup(this).on_pointer_up(event.position.y.as_f32(), window, cx);
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                get_popup(this).on_pointer_up(event.position.y.as_f32(), window, cx);
            }),
        )
    }

    /// Wraps a popup panel with the shared open/close/drag animation and matching
    /// concave corner fillets.
    pub fn wrap_panel(
        &self,
        base_id: &'static str,
        height: f32,
        body: impl IntoElement,
    ) -> impl IntoElement {
        if self.is_hidden() || (self.preparing
            && !self.is_closing()
            && matches!(super::get_swipe_state(), super::SwipeState::Idle))
        {
            return div()
                .size_full()
                .when(self.corners.show_left(), |el| el.pl(px(CORNER_FILLET_SIZE)))
                .when(self.corners.show_right(), |el| el.pr(px(CORNER_FILLET_SIZE)))
                .opacity(0.)
                .child(body)
                .into_any_element();
        }
        wrap_widget_animation_with_popup_corners(
            base_id,
            self.close_started.is_some(),
            height,
            self.corners,
            body,
        )
        .into_any_element()
    }
}

/// Vsync-locked 120 FPS window-resize animator with rounded-pixel deduplication.
/// Used by dynamic-list widgets (`BluetoothWidget`, `WifiWidget`) so they never fall back
/// to 60 FPS timers or spam redundant Wayland surface commits.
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

/// Coalesces high-frequency slider drags (120-1000 Hz pointer input) so at most one
/// background command (`brightnessctl`, `pactl`, etc.) runs at a time, always applying
/// the newest value as soon as the previous command finishes.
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

/// Shared compact header icon button used by Bluetooth, Wi-Fi, and other popup headers.
pub fn header_icon_button(
    id: &'static str,
    icon_path: &'static str,
    icon_size: f32,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(
            svg()
                .path(icon_path)
                .size(px(icon_size))
                .text_color(crate::config::text_color()),
        )
}

pub fn format_elapsed(since: Instant) -> String {
    let secs = since.elapsed().as_secs();
    if secs < 60 {
        format!("{secs}")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// Shared spinning refresh button with elapsed-seconds counter in the center.
pub fn refresh_button(
    id: &'static str,
    spinning: bool,
    last_updated: Instant,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let icon = svg()
        .path("icons/refresh.svg")
        .size(px(22.))
        .text_color(crate::config::text_color());

    let icon_el: gpui::AnyElement = if spinning {
        icon.with_animation(
            (id, 1usize),
            gpui::Animation::new(Duration::from_millis(1800)).repeat(),
            |el, delta| el.with_transformation(gpui::Transformation::rotate(gpui::percentage(delta))),
        )
        .into_any_element()
    } else {
        icon.into_any_element()
    };

    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xffffff1a)))
        .active(|style| style.opacity(0.7))
        .on_click(listener)
        .child(icon_el)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(8.))
                .font_weight(FontWeight::BOLD)
                .text_color(crate::config::text_color())
                .child(format_elapsed(last_updated)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_corners_extra_width_matches_visible_fillets() {
        for corners in [PopupCorners::Both, PopupCorners::FlushLeft, PopupCorners::FlushRight] {
            let count = corners.show_left() as u8 + corners.show_right() as u8;
            assert_eq!(corners.extra_width(), count as f32 * CORNER_FILLET_SIZE);
        }
        assert!(PopupCorners::FlushLeft.show_right());
        assert!(!PopupCorners::FlushLeft.show_left());
        assert!(PopupCorners::FlushRight.show_left());
        assert!(!PopupCorners::FlushRight.show_right());
    }

    #[test]
    fn placements_clamp_to_screen_edges_and_select_flush_corner() {
        let (margin, corners) = right_aligned_placement(50.0, 300.0);
        assert_eq!(margin, 0.0);
        assert_eq!(corners, PopupCorners::FlushRight);

        let (margin, corners) = right_aligned_placement(400.0, 300.0);
        assert_eq!(margin, 214.0);
        assert_eq!(corners, PopupCorners::Both);

        let (margin, corners) = left_aligned_placement(20.0, 200.0);
        assert_eq!(margin, 0.0);
        assert_eq!(corners, PopupCorners::FlushLeft);

        let (margin, corners) = left_aligned_placement(300.0, 200.0);
        assert_eq!(margin, 164.0);
        assert_eq!(corners, PopupCorners::Both);
    }
}
