#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(grep '^version' "$ROOT/Cargo.toml" | head -1 | sed 's/.*"\(.*\)"/\1/')"
DIST_DIR="$ROOT/dist"
TARGET="x86_64-pc-windows-msvc"
OUT="$DIST_DIR/BUTTno-${VERSION}-windows-x64.exe"

cd "$ROOT"
export CFLAGS="${CFLAGS:-} -Wno-incompatible-pointer-types"
cargo xwin build --release --target "$TARGET"
mkdir -p "$DIST_DIR"
cp "$ROOT/target/$TARGET/release/buttno.exe" "$OUT"
chmod +x "$OUT"
echo "$OUT"
