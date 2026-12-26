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
