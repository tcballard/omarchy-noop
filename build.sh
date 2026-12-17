#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Build outside the plugin directory so omarchy-shell's file watcher never flickers
TARGET_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/omarchy-noop-target"

echo "Building noop-whoop (release)…"
cargo build --release --manifest-path "$DIR/backend/Cargo.toml" --target-dir "$TARGET_DIR"

cp "$TARGET_DIR/release/noop-whoop" "$DIR/noop-whoop.new"
chmod +x "$DIR/noop-whoop.new"
mv -f "$DIR/noop-whoop.new" "$DIR/noop-whoop"
echo "Installed $DIR/noop-whoop"
