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

## Exact & dynamic content sizing — measure real sizes, fit content live

**All popup widgets must dynamically change their size to fit their content:**
- Every widget must open at its exact measured content width and content height **and** dynamically resize whenever its content changes while open (filtering/searching, list refreshes, empty states, section toggles, or async updates), animating smoothly at 120 FPS via `ResizeAnimator` in [popup.rs](src/ui/popup.rs) (guarded by `!self.popup.is_closing()`). Widgets must never leave blank dead space from a previous larger state or clip/squish content into a stale smaller window.
- Give every section a shared, explicit height constant (`PADDING`, `HEADER_ROW_HEIGHT`, `GAP`, `DIVIDER_HEIGHT`, `EMPTY_HEIGHT`, `ROW_HEIGHT`) and use fixed `.h(px(ROW_HEIGHT))` on rows. Put `.flex_none()` on fixed-height headers, dividers, and rows (and `.min_h_0().overflow_hidden()` on list containers) so items never squish vertically while `ResizeAnimator` transitions between heights.
- For list widgets, fetch the initial item list in the background before opening the window so the first frame is already the right height.
- Do not estimate text widths (`chars * px_per_char`). Measure real sizes with `window.text_system().shape_line(...)` (see `measure_text_width`, `bluetooth_widget_width`, and `wifi_widget_width` in [main.rs](src/main.rs), and `launcher_widget_width` in [launcher_window.rs](src/ui/launcher_window.rs)) and cache `(target_w, target_h)` (e.g. `cached_target_size: Option<(f32, f32)>`), invalidating only when the content, query, or visible slice changes so `render()` does not re-shape text on every frame or cursor blink.
- For retained/reusable surfaces (such as the prewarmed launcher), resize to the fresh content's target dimensions before `window.set_layer_popup_visible(true)` so reopening starts directly at the new session's exact size.

## Assets

Register every new SVG/asset added under `assets/` in `Assets::load` in [assets.rs](src/assets.rs) (`include_bytes!`). Unregistered paths return `None` and render blank without a compile error.

## Outlines

Use the appropriate outline style instead of filled brighter panels:
- **Corner-only outline** (see `status_card` in [updates_window.rs](src/ui/updates_window.rs#L802-L855)): four `absolute()`-positioned `9px × 9px` divs with `border_t_1`/`border_b_1` + `border_l_1`/`border_r_1` in `rgba(0xffffff44)` on a `.relative()` container, with no background fill.
- **Full border** (e.g. focused inputs like `updates-password-input`): `border_1().border_color(...)` with rounded corners.

## Theme colors (single source of truth)

Use vivid colors for icons and controls. Keep labels, numbers, and other text muted and low-saturation, with enough contrast to read easily. Use separate theme roles when an icon and its text need different colors.

Explicitly configure every UI color in Tybar’s user config. Set `background_color`, `accent_color`, and `secondary_accent_color` at the top level and every `ColorsConfig` field under `[colors]`, even when multiple roles share a value. Include new roles when updating the theme.

**Every visible color in the UI must be configurable** through [config.rs](src/config.rs) (`Config`, `ColorsConfig`, `ColorKey`, and `ThemeColors`) and editable live in the theme customization widget ([theme_window.rs](src/ui/theme_window.rs)).

- Do **not** hardcode `rgb(...)` or `rgba(...)` literals for visible backgrounds, accents, switches, sliders, icons, borders, highlights, or text in widgets or `topbar.rs`.
- Read colors from the `crate::config::*` accessors (e.g. `background_color()`, `accent_color()`, `secondary_accent_color()`, `switch_color()`, `slider_color()`, `text_color()`, `text_color_alpha(alpha)`, `accent_color_alpha(alpha)`, `cpu_color()`, `memory_color()`, `disk_color()`, `power_color()`, `success_color()`, `danger_color()`, `clock_color()`, `wifi_text_color()`, `wifi_icon_rgb()`, `highlight_color()`, `workspace_text_color()`, `arch_logo_rgb()`, `power_button_color()`, `battery_color()`, `hardware_color()`).
- When adding a new UI element with a distinct color role, add its key to `ColorsConfig`, `ColorKey`, `ThemeColors`, `couple_to_accent`, `set_color`, and `save_colors_to_config` in [config.rs](src/config.rs), and increment `THEME_ROWS` in [theme_window.rs](src/ui/theme_window.rs) so it appears in the live color picker.
