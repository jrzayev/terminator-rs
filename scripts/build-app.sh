#!/usr/bin/env bash
# Build "Terminator RS.app" for macOS from a compiled program: build-app.sh [PROGRAM] [OUT_DIR]
set -euo pipefail
cd "$(dirname "$0")/.."

bin="${1:-target/release/terminator-rs}"
app="${2:-target/release}/Terminator RS.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ "$(uname -s)" == "Darwin" ]] || { echo "this needs macOS"; exit 1; }
[[ -x "$bin" ]] || { echo "$bin not found, run: cargo build --release"; exit 1; }

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/terminator-rs"
cp assets/terminator-rs.icns "$app/Contents/Resources/"
sed "s/@VERSION@/$version/" assets/Info.plist > "$app/Contents/Info.plist"
codesign --force --sign - "$app"
echo "$app"
