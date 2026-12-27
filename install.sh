#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")"
if [ "${1:-}" = "-dev" ]; then
    cargo build
    bin="./target/debug/tybar"
    mode="dev"
else
    cargo build --release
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

systemctl --user daemon-reload
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig 2>/dev/null || true
systemctl --user stop tybar.service 2>/dev/null || true
if pkill -x tybar 2>/dev/null; then
    sleep 0.2
fi
systemctl --user start tybar.service
echo "Installed ($mode) and restarted tybar.service."
