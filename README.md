# TYBAR

A nice looking, smoothly animated, performant, all purpose status bar for wayland desktops. Written in rust, targetting smooth 120fps on laptops.

## Building

```bash
cargo build --release
```

## Configuration

Configurable in the xdg-config-dir, usually `~/.config/tybar/config.toml`

## Desktop portals

Tybar provides FileChooser through Quickfiles and AppChooser through a searchable
launcher popup. When OpenURI asks for a choice, select an application ID with
Enter or a click. Escape cancels. The portal opens the URI with the selected app.
If a default handler is already set, OpenURI may skip the chooser.

### Niri

Run `./install.sh` or build the Arch package. Both install Tybar and its
InputCapture and ScreenCast companions. Install `xdg-desktop-portal-wlr`, `grim` and `slurp`
for screenshots and optional monitor-only sharing. Merge [the portal preferences](resources/niri-portals.conf)
into `~/.config/xdg-desktop-portal/niri-portals.conf` or create it from the example. Log out and back in to reload the services.

- PickColor runs Niri's interactive eyedropper and returns normalized RGB.
  Ordinary Screenshot calls go to the wlroots backend.
- ScreenCast uses Niri’s PipeWire service. Search for a display, window or
  Niri Dynamic Cast Target. The requesting app controls which types appear
  and whether multiple sources are allowed. Hover or use the arrow keys
  to preview the highlighted source. The picker opens a local PipeWire preview
  for the highlighted display or window and stops it when you switch sources
  or close the picker. It requires GStreamer with `pipewiresrc`, `videorate`,
  `videoscale` and `videoconvert`. When Niri’s ScreenCast service is missing,
  `wf-recorder` can still preview displays. Window previews require the service.
  Run `scripts/test-screenshare.py --simulate` to browse real Niri sources
  without sending the selected stream to a requesting application.

  Click or press Space to toggle
  sources in multi-select mode, then click Share or press Enter. Escape cancels.
  Dynamic sharing starts blank until you run `niri msg action set-dynamic-cast-window`
  or `niri msg action set-dynamic-cast-monitor`. Use `niri msg action clear-dynamic-cast-target`
  to blank it again. Each session requires a fresh selection.
  Check for `org.gnome.Mutter.ScreenCast` with `busctl --user list`. If missing,
  start Niri through `niri-session` with PipeWire running. For monitor-only
  sharing without that service, set `org.freedesktop.impl.portal.ScreenCast=wlr;`
  and merge [these chooser settings](resources/tybar-wlr.conf) into
  `~/.config/xdg-desktop-portal-wlr/niri`.
- InputCapture asks for keyboard and/or pointer access for each session.
  Deny is selected initially. Escape cancels. To end an active capture, run
  `/usr/lib/tybar-input-portal --release`. Consider binding that command to a
  Niri shortcut with `allow-inhibiting=false` before using a software KVM.
  The companion does not provide clipboard sharing.

The InputCapture companion is adapted from [Qingswe/niri-input-portal](https://github.com/Qingswe/niri-input-portal/tree/49f82a63ca53b0137ad4eea08f4cd9d72642a22b)
under its [MIT license](vendor/niri-input-portal/LICENSE).

The separate ScreenCast service adapts [pantarune/niri-screenshare](https://github.com/pantarune/niri-screenshare/tree/2b78dff8904adb642fcc916a7945a4ab684fd1ff)
under [GPL-3.0-or-later](vendor/tybar-screencast/LICENSE). Tybar supplies its
picker over D-Bus. The service supports multiple streams and leaves portal
preferences under user control.
