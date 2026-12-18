#!/usr/bin/env bash
# Build a .deb package. On Linux builds natively, elsewhere uses Docker.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "$(uname -s)" == "Linux" ]]; then
    command -v cargo >/dev/null || { echo "cargo not found: install Rust from https://rustup.rs"; exit 1; }
    command -v cargo-deb >/dev/null || cargo install cargo-deb --locked
    rm -f target/debian/*.deb
    cargo deb
    ls -1 target/debian/*.deb
else
    command -v docker >/dev/null || { echo "docker is required on non-Linux hosts"; exit 1; }
    docker info >/dev/null 2>&1 || { echo "docker daemon is not running"; exit 1; }
    PLATFORM="${PLATFORM:-linux/amd64}"
    mkdir -p dist
    rm -f dist/*.deb
    docker run --rm --platform "$PLATFORM" -v "$PWD":/src:ro -v "$PWD/dist":/out rust:1-bookworm bash -c '
        set -e
        mkdir /build && cd /src && tar --exclude=./target --exclude=./dist -cf - . | tar -xf - -C /build
        cd /build
        cargo install cargo-deb --locked
        cargo deb
        cp target/debian/*.deb /out/
    '
    ls -1 dist/*.deb
fi
