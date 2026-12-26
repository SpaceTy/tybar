#!/usr/bin/env sh
set -e

cd "$(dirname "$0")"
cargo build --release
install -m 755 ./target/release/tybar "$HOME/.local/bin/tybar"
pkill -x tybar || true
nohup "$HOME/.local/bin/tybar" >/dev/null 2>&1 &
echo "Installed and restarted tybar."
