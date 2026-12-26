# AGENTS.md

## Smooth popup widget close animations

When building or updating dropdown/popup widgets (Bluetooth, Wi-Fi, Control, Hardware, Tray, etc.), follow the pattern from commit `11e80ee` (`Exact Bluetooth widget height and smooth cubic ease-in-out close`) so open/close animations stay smooth without hitching or sliding empty space:

1. **Use cubic ease-in-out (`close_ease`) for closing** — defined in [mod.rs](src/ui/mod.rs):
   ```rust
   pub fn close_ease(t: f32) -> f32 {
       let t = t.clamp(0.0, 1.0);
       if t < 0.5 {
           4.0 * t * t * t
       } else {
           1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
       }
   }
   ```
   The slow start hides any compositor focus-switch hitch on the first frames, and the slow end settles cleanly. Use `WIDGET_CLOSE_DURATION` and `wrap_widget_animation_with_corners(...)`.

2. **Size the layer-shell window to the exact content height** — avoid oversizing popup windows to a fixed `max_height`.
   - Give every section a shared, explicit height constant (e.g. `PADDING`, `HEADER_ROW_HEIGHT`, `GAP`, `DIVIDER_HEIGHT`, `EMPTY_HEIGHT`, `ROW_HEIGHT`).
   - Compute `base_height + content_height`, clamped to `max_height` and `.round()`ed, when building `WindowOptions` (see `bluetooth_widget_height` in [main.rs](src/main.rs)).
   - For list widgets, fetch the initial item count before opening the window so the first frame is already the right height (see `toggle_bluetooth_widget` in [topbar.rs](src/topbar.rs)).
   - Use fixed `.h(px(ROW_HEIGHT))` on rows instead of vertical padding so rendered height matches the formula exactly.
   - Keep `h_full()` on the root panel and animate the panel + concave corner fillets together via `wrap_widget_animation_with_corners`.

## Shared swipe gesture & animation helpers

Use `BluetoothWidget` in [window.rs](src/ui/window.rs) as the reference implementation for popup widget animations and touch/drag gestures. Share logic via [mod.rs](src/ui/mod.rs) instead of duplicating swipe state or animation math across widgets:

- **1:1 finger-position tracking:** Drive open/close progress via `set_swipe_drag_y(Some(y))` during drag and `set_swipe_drag_y(None)` on release so `wrap_widget_animation_with_corners` handles:
  - `SwipeState::Dragging(y)` — locks panel and concave corner fillets directly to `y / h`.
  - `SwipeState::Settling { last_y }` — settles smoothly from `last_y / h` to `1.0` (never teleporting to `0.0`).
  - `SwipeState::Settled` — renders statically at `1.0` until `closing` starts so re-renders never replay the open animation.
  - `SwipeState::Closing(ratio)` — preserves the release ratio across every frame of the close animation and scales `WIDGET_CLOSE_DURATION` proportionally.
- **Swipe-up to close:** Always handle both `on_mouse_up` and `on_mouse_up_out` using `finish_pointer(...)` (since dragging past `y < 0` fires `on_mouse_up_out`). Close when dragged up `>= 80px`; otherwise call `set_swipe_drag_y(None)` and `cx.notify()` so the widget never freezes mid-drag.
- **Topbar swipe-down:** Track real widget pill bounds with `gpui::canvas` inside `module_pill` (never rely on click-recorded positions), and use window-level `window.on_mouse_event` so drags continue tracking past the 28px bar height.

## Use real sizes, never estimate

When sizing popup windows or UI elements, do not estimate dimensions with heuristics like `chars * px_per_char`. Measure real sizes from GPUI:
- For text widths, pass `&Window` and use `window.text_system().shape_line(...)` with the actual font size and weight (see `measure_text_width`, `bluetooth_widget_width`, and `wifi_widget_width` in [main.rs](src/main.rs)).
- For chrome (padding, gaps, icons, controls), derive totals from the actual layout constants used in rendering.
