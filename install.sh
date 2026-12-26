#!/usr/bin/env sh
set -e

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
install -m 755 "$bin" "$HOME/.local/bin/tybar"
pkill -x tybar || true
nohup "$HOME/.local/bin/tybar" >/dev/null 2>&1 &
echo "Installed ($mode) and restarted tybar."
