# Bluetooth Widget

A lightweight GPUI-based Bluetooth device manager for Linux.

## What It Does

Displays and manages Bluetooth devices with a simple, clean interface.

## Building

```bash
cargo build --release
```

## Running

```bash
cargo run
```

## Architecture

- `main.rs` - Entry point, window setup and lifecycle (Wayland layer-shell on Wayland, top-right fallback otherwise)
- `ui/` - GPUI interface components
- `assets/` - Embedded SVG icons
- `bluetooth.rs` - Bluetooth device communication
- `config.rs` - Configuration management
- `vendor/` - Patched GPUI crates for compatibility with the stable Rust toolchain

## Configuration

Set `show_tray_outline = false` in `~/.config/tybar/config.toml` to hide the
corner outline around the system tray group (also toggleable in the theme widget).

## Spacing

Set `element_padding` in `~/.config/tybar/config.toml` to change the gap between
topbar elements (default `2.0`).

```toml
element_padding = 4.0
```

## Quickfiles

Add `"quickfiles"` to `layout.right` in `~/.config/tybar/config.toml` and restart Tybar.
Left-click the folder icon for the six newest downloads. Right-click to browse
folders. Click a saved place or type a path to filter the list. Use ↑ and ↓ to
select, Tab to complete, Enter to open, Ctrl+L to clear, and Escape to dismiss.
Files open in their default application.

```toml
[quickfiles]
downloads = "~/Downloads"
places = ["~", "~/Downloads", "~/Documents", "~/Pictures", "~/Music"]
```
