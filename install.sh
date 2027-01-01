#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")"
if [ "${1:-}" = "-dev" ]; then
    cargo build
    cargo build --locked --manifest-path vendor/niri-input-portal/Cargo.toml
    cargo build --locked --manifest-path vendor/tybar-screencast/Cargo.toml
    bin="./target/debug/tybar"
    mode="dev"
else
    cargo build --release
    cargo build --locked --manifest-path vendor/niri-input-portal/Cargo.toml --release
    cargo build --locked --manifest-path vendor/tybar-screencast/Cargo.toml --release
    bin="./target/release/tybar"
    mode="release"
fi

bin_dir="/usr/bin"
systemd_dir="/usr/lib/systemd/user"
dbus_dir="/usr/share/dbus-1/services"
portal_dir="/usr/share/xdg-desktop-portal/portals"

if [ "$(id -u)" -eq 0 ]; then
    as_root() { "$@"; }
else
    as_root() { sudo "$@"; }
fi

as_root install -Dm755 "$bin" "$bin_dir/tybar"
as_root install -Dm644 resources/tybar.service "$systemd_dir/tybar.service"
as_root sed -i "s|@BINDIR@|$bin_dir|g" "$systemd_dir/tybar.service"
as_root install -Dm644 resources/org.freedesktop.impl.portal.desktop.tybar.service \
    "$dbus_dir/org.freedesktop.impl.portal.desktop.tybar.service"
as_root sed -i "s|@BINDIR@|$bin_dir|g" \
    "$dbus_dir/org.freedesktop.impl.portal.desktop.tybar.service"
as_root install -Dm644 resources/tybar.portal "$portal_dir/tybar.portal"

profile=release
if [ "$mode" = dev ]; then profile=debug; fi
as_root install -Dm755 "vendor/niri-input-portal/target/$profile/niri-input-portal" "/usr/lib/tybar-input-portal"
as_root install -Dm755 "vendor/tybar-screencast/target/$profile/niri-screenshare" "/usr/lib/tybar-cast"
as_root install -Dm644 "vendor/niri-input-portal/data/niri-input.portal" "/usr/share/xdg-desktop-portal/portals/tybar-input.portal"
as_root install -Dm644 "resources/tybar-cast.portal" "/usr/share/xdg-desktop-portal/portals/tybar-cast.portal"
as_root install -Dm644 "vendor/niri-input-portal/data/niri-input-portal.service" "/usr/lib/systemd/user/tybar-input-portal.service"
as_root install -Dm644 "resources/tybar-cast.service" "/usr/lib/systemd/user/tybar-cast.service"
as_root install -Dm644 "vendor/niri-input-portal/data/org.freedesktop.impl.portal.desktop.niri-input.service" "/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.tybar-input.service"
as_root install -Dm644 "resources/org.freedesktop.impl.portal.desktop.tybar_cast.service" "/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.tybar_cast.service"
as_root install -Dm644 "vendor/niri-input-portal/LICENSE" "/usr/share/licenses/tybar/niri-input-portal"
as_root install -Dm644 "vendor/tybar-screencast/LICENSE" "/usr/share/licenses/tybar/niri-screenshare"

systemctl --user daemon-reload
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig 2>/dev/null || true
systemctl --user stop tybar.service 2>/dev/null || true
if pkill -x tybar 2>/dev/null; then
    sleep 0.2
fi
systemctl --user start tybar.service
echo "Installed ($mode) and restarted tybar.service."
