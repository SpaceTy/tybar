# AGENTS.md

## File size & module organization

Keep every Rust source file under `src/` at **300 lines or fewer**. Split larger modules into focused submodules (e.g. `mod.rs`, `render.rs`, `actions.rs`, `sizing.rs`) rather than accumulating monoliths.

## Popup widget architecture (single source of truth)

All popup widgets share one tested implementation in [src/ui/popup/](src/ui/popup/mod.rs) and [mod.rs](src/ui/mod.rs). **Do not duplicate** unfocus-close listeners, `start_close`, swipe-up pointer state, `WindowOptions`, panel chrome, or timer-based animations inside individual widgets:

1. **Window creation (`build_popup_window_options`)** — build every popup's `WindowOptions` via `PopupWindowSpec` (`PopupWindowSpec::right(...)` / `PopupWindowSpec::left(...)`) + `build_popup_window_options` in [window.rs](src/ui/popup/window.rs).
   - It automatically sets `WindowBackgroundAppearance::Transparent`, adds exact fillet width (`PopupCorners::extra_width()`), configures Wayland LayerShell + X11 fallback positioning, and disables GPUI frame-rate throttling (`inactive_frame_interval: None`, `low_power_frame_interval: None`, `thermal_frame_interval: None`) so animations stay locked to 120 FPS.
   - Use `right_aligned_placement(...)` / `left_aligned_placement(...)` to compute `(margin, PopupCorners)` instead of hand-coding `72.0` / `36.0` fillet math.
   - Always pass `PopupCorners` (`Both`, `FlushLeft`, `FlushRight`) rather than raw `flush_left`/`flush_right` booleans; `self.popup.panel_body(...)` and `self.popup.panel_body_raw(...)` automatically apply `self.popup.corners.apply_bottom_rounding(...)` and theme background/text colors so left-anchored and right-anchored widgets never hide the wrong corner fillet.

2. **Lifecycle, panel chrome, swipe-up, and animations (`PopupWidget` + `PopupLifecycle`)** — store a `popup: PopupLifecycle` field and implement the one-method `PopupWidget` trait (`fn popup_mut(&mut self) -> &mut PopupLifecycle`) on every popup widget:
   - Auto-close on unfocus: `PopupLifecycle::observe::<Self>(window, cx)` (handles `was_active`, `close_on_unfocus`, and the `mouse_down` grace period).
   - Opening delay / retained surfaces: use `self.popup.prepare(window, cx)`, `PopupLifecycle::prewarm(...)`, and `.retained(...)`.
   - Closing animation: delegate `start_close` to `self.popup.start_close(window, cx)` (uses `WIDGET_CLOSE_DURATION` + cubic ease-in-out `close_ease`).
   - Panel body & swipe-up to close: build the root panel with `self.popup.panel_body(id, cx)` (sets size, flex-col, theme background/text, bottom corner rounding, and attaches swipe-up handlers automatically) or `self.popup.panel_body_raw(id)` for widgets with internal drags (sliders, dials) that call `popup.on_pointer_down` / `popup.ignore_swipe` / `popup.on_pointer_move` / `popup.on_pointer_up`.
   - Panel wrapping: finish `render()` with `self.popup.wrap_viewport(id, window, body)` (or `self.popup.wrap_panel(id, height, body)` when passing an explicit height).
   - Shared UI chrome in [chrome.rs](src/ui/popup/chrome.rs): use `horizontal_divider`, `vertical_divider`, `corner_outline`, `slider_track_and_thumb`, `header_icon_button`, `refresh_button`, `format_elapsed`, `measure_text_width`, `measure_text_width_with_system`, and `set_input_region_size`.

3. **Topbar swipe-down registration (`PopupKind`)** — when adding a new popup widget in [src/topbar/](src/topbar/mod.rs):
   - Add a variant to `enum PopupKind` and `PopupKind::ALL` in [state.rs](src/topbar/state.rs). The compiler enforces exhaustive wiring in `notify_swipe_widget`, `close_swipe_widget`, and `open_swipe_widget` in [swipe.rs](src/topbar/swipe.rs).
   - Use `module_pill` (which calls `track_pill_bounds` automatically via `PopupKind::from_id`) or call `track_pill_bounds(PopupKind::..., self.pill_bounds.clone())` for custom pill layouts.
   - Keep `window.on_mouse_event` handlers filtered to `DispatchPhase::Bubble` so drags don't double-fire.

4. **Vsync-locked 120 FPS custom animations & smooth controls:**
   - Never drive UI animations with `timer(Duration::from_millis(16))` or `timer(Duration::from_millis(8))`. Use `DynamicSize` / `ResizeAnimator` (for window resizes) or `ProgressAnimator` (for `0.0..=1.0` transitions) in [animators.rs](src/ui/popup/animators.rs), which tick via `window.on_next_frame(...)` locked to Wayland `wl_surface.frame`.
   - Use `SliderCoalescer` in [animators.rs](src/ui/popup/animators.rs) for any subprocess-backed slider so high-rate pointer drags stay at 120 FPS without spawning subprocess storms.
   - Never block the UI thread when opening popups: fetch D-Bus/CLI data on `cx.background_executor()` before calling `cx.open_window(...)` so the first frame has exact dimensions without stuttering.

## Exact & dynamic content sizing — measure real sizes, fit content live

**All popup widgets must dynamically change their size to fit their content:**
- Every widget must open at its exact measured content width and content height **and** dynamically resize whenever its content changes while open (filtering/searching, list refreshes, empty states, section toggles, submenu expansion, or async updates), animating smoothly at 120 FPS via `DynamicSize` / `ResizeAnimator` in [animators.rs](src/ui/popup/animators.rs) (guarded by `!self.popup.is_closing()`). Widgets must never leave blank dead space from a previous larger state or clip/squish content into a stale smaller window.
- Give every section a shared, explicit height constant (`PADDING`, `HEADER_ROW_HEIGHT`, `GAP`, `DIVIDER_HEIGHT`, `EMPTY_HEIGHT`, `ROW_HEIGHT`) and use fixed `.h(px(ROW_HEIGHT))` on rows. Put `.flex_none()` on fixed-height headers, dividers, and rows (and `.min_h_0().overflow_hidden()` on list containers) so items never squish vertically while `ResizeAnimator` transitions between heights.
- For list widgets, fetch the initial item list in the background before opening the window so the first frame is already the right height.
- Do not estimate text widths (`chars * px_per_char`). Measure real sizes with `measure_text_width` / `measure_text_width_with_system` in [chrome.rs](src/ui/popup/chrome.rs) (see `bluetooth_widget_width` in [src/ui/window/mod.rs](src/ui/window/mod.rs), `wifi_widget_width` in [src/ui/wifi_window/mod.rs](src/ui/wifi_window/mod.rs), `tray_menu_width` in [src/ui/tray_menu/sizing.rs](src/ui/tray_menu/sizing.rs), and `launcher_widget_width` in [src/ui/launcher_window/sizing.rs](src/ui/launcher_window/sizing.rs)) and cache `(target_w, target_h)` (via `DynamicSize` or `cached_target_size: Option<(f32, f32)>`), invalidating only when the content, query, or visible slice changes so `render()` does not re-shape text on every frame or cursor blink.
- For retained/reusable surfaces (such as the prewarmed launcher), resize to the fresh content's target dimensions before `window.set_layer_popup_visible(true)` so reopening starts directly at the new session's exact size.

## Assets

Register every new SVG/asset added under `assets/` in `Assets::load` in [assets.rs](src/assets.rs) (`include_bytes!`). Unregistered paths return `None` and render blank without a compile error.

## Outlines

Use the appropriate outline style instead of filled brighter panels:
- **Corner-only outline** via `corner_outline(...)` in [chrome.rs](src/ui/popup/chrome.rs) (used in `render_status_card` in [src/ui/updates_window/sections.rs](src/ui/updates_window/sections.rs) and the topbar workspace indicator): four `absolute()`-positioned corner divs with `border_t_1`/`border_b_1` + `border_l_1`/`border_r_1` in a theme alpha color on a `.relative()` container, with no background fill.
- **Full border** (e.g. focused inputs like `updates-password-input`): `border_1().border_color(...)` with rounded corners.

## Theme colors (single source of truth)

Use vivid colors for icons and controls. Keep labels, numbers, and other text muted and low-saturation, with enough contrast to read easily. Use separate theme roles when an icon and its text need different colors.

Explicitly configure every UI color in Tybar’s user config. Set `background_color`, `accent_color`, and `secondary_accent_color` at the top level and every `ColorsConfig` field under `[colors]`, even when multiple roles share a value. Include new roles when updating the theme.

**Every visible color in the UI must be configurable** through [src/config/](src/config/mod.rs) (`Config`, `ColorsConfig`, `ColorKey`, and `ThemeColors`) and editable live in the theme customization widget ([src/ui/theme_window/](src/ui/theme_window/mod.rs)).

- Do **not** hardcode `rgb(...)` or `rgba(...)` literals for visible backgrounds, accents, switches, sliders, icons, borders, highlights, or text in widgets or `src/topbar/`.
- Read colors from the `crate::config::*` accessors (e.g. `background_color()`, `accent_color()`, `secondary_accent_color()`, `switch_color()`, `slider_color()`, `text_color()`, `text_color_alpha(alpha)`, `accent_color_alpha(alpha)`, `cpu_color()`, `memory_color()`, `disk_color()`, `power_color()`, `success_color()`, `danger_color()`, `clock_color()`, `wifi_text_color()`, `wifi_icon_rgb()`, `highlight_color()`, `workspace_text_color()`, `arch_logo_rgb()`, `power_button_color()`, `battery_color()`, `hardware_color()`).
- When adding a new UI element with a distinct color role, add its key to `ColorsConfig`, `ColorKey`, `ThemeColors`, `couple_to_accent`, `set_color`, and `save_colors_to_config` in [src/config/](src/config/mod.rs), and update [src/ui/theme_window/](src/ui/theme_window/mod.rs) so it appears in the live color picker.
