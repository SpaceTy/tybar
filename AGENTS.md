# AGENTS.md

## Popup widget architecture (single source of truth)

All popup widgets share one tested implementation in [popup.rs](src/ui/popup.rs) and [mod.rs](src/ui/mod.rs). **Do not duplicate** unfocus-close listeners, `start_close`, swipe-up pointer state, `WindowOptions`, or timer-based animations inside individual widgets:

1. **Window creation (`build_popup_window_options`)** — build every popup's `WindowOptions` via `PopupWindowSpec` + `build_popup_window_options` in [popup.rs](src/ui/popup.rs).
   - It automatically sets `WindowBackgroundAppearance::Transparent`, adds exact fillet width (`PopupCorners::extra_width()`), configures Wayland LayerShell + X11 fallback positioning, and disables GPUI frame-rate throttling (`inactive_frame_interval: None`, `low_power_frame_interval: None`, `thermal_frame_interval: None`) so animations stay locked to 120 FPS.
   - Use `right_aligned_placement(...)` / `left_aligned_placement(...)` to compute `(margin, PopupCorners)` instead of hand-coding `72.0` / `36.0` fillet math.
   - Always pass `PopupCorners` (`Both`, `FlushLeft`, `FlushRight`) rather than raw `flush_left`/`flush_right` booleans, and call `self.popup.corners.apply_bottom_rounding(...)` on the panel body so left-anchored and right-anchored widgets never hide the wrong corner fillet.

2. **Lifecycle, auto-close, swipe-up, and animations (`PopupLifecycle`)** — store a `popup: PopupLifecycle` field on every popup widget:
   - Auto-close on unfocus: `PopupLifecycle::observe_activation(window, cx, |w| &mut w.popup)` (handles `was_active`, `close_on_unfocus`, and the `mouse_down` grace period).
   - Closing animation: delegate `start_close` to `self.popup.start_close(window, cx)` (uses `WIDGET_CLOSE_DURATION` + cubic ease-in-out `close_ease`).
   - Swipe-up to close: use `PopupLifecycle::attach_swipe_handlers(panel, cx, |w| &mut w.popup)` so `on_mouse_down`, `on_mouse_move` (with `mouse_down` + `pressed_button` + `swipe_ignore` guards), `on_mouse_up`, and `on_mouse_up_out` are always wired identically. For widgets with internal drags (sliders, dials), call `popup.on_pointer_down` / `popup.ignore_swipe` / `popup.on_pointer_move` / `popup.on_pointer_up`.
   - Panel wrapping: finish `render()` with `self.popup.wrap_panel(id, height, body)` which wraps `wrap_widget_animation_with_popup_corners(...)`.

3. **Topbar swipe-down registration (`PopupKind`)** — when adding a new popup widget in [topbar.rs](src/topbar.rs):
   - Add a variant to `enum PopupKind` and `PopupKind::ALL`. The compiler enforces exhaustive wiring in `notify_swipe_widget`, `close_swipe_widget`, and `open_swipe_widget`.
   - Use `module_pill` (which calls `track_pill_bounds` automatically via `PopupKind::from_id`) or call `track_pill_bounds(PopupKind::..., self.pill_bounds.clone())` for custom pill layouts.
   - Keep `window.on_mouse_event` handlers filtered to `DispatchPhase::Bubble` so drags don't double-fire.

4. **Vsync-locked 120 FPS custom animations & smooth controls:**
   - Never drive UI animations with `timer(Duration::from_millis(16))` or `timer(Duration::from_millis(8))`. Use `ResizeAnimator` (for window resizes) or `ProgressAnimator` (for `0.0..=1.0` transitions) in [popup.rs](src/ui/popup.rs), which tick via `window.on_next_frame(...)` locked to Wayland `wl_surface.frame`.
   - Use `SliderCoalescer` in [popup.rs](src/ui/popup.rs) for any subprocess-backed slider so high-rate pointer drags stay at 120 FPS without spawning subprocess storms.
   - Never block the UI thread when opening popups: fetch D-Bus/CLI data on `cx.background_executor()` before calling `cx.open_window(...)` so the first frame has exact dimensions without stuttering.

## Exact sizing — measure real sizes, never estimate

Size every layer-shell popup window to its exact content height and measured width:
- Give every section a shared, explicit height constant (`PADDING`, `HEADER_ROW_HEIGHT`, `GAP`, `DIVIDER_HEIGHT`, `EMPTY_HEIGHT`, `ROW_HEIGHT`) and use fixed `.h(px(ROW_HEIGHT))` on rows.
- For list widgets, fetch the initial item list in the background before opening the window so the first frame is already the right height.
- Do not estimate text widths (`chars * px_per_char`). Measure real sizes with `window.text_system().shape_line(...)` (see `measure_text_width`, `bluetooth_widget_width`, and `wifi_widget_width` in [main.rs](src/main.rs)) and cache the result so `render()` does not re-shape text every frame.
