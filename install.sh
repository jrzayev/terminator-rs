#!/bin/sh
# Install or update Terminator RS from the latest GitHub release.
# BIN_DIR sets where the program goes when no .deb is used (default: ~/.local/bin).
# APP_DIR sets where the macOS app goes (default: /Applications).
set -eu

URL="${TERMINATOR_RS_URL:-https://github.com/jrzayev/terminator-rs/releases/latest/download}"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
APP="Terminator RS.app"

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Download a release file and compare it with SHA256SUMS
get() {
    say "Downloading $1"
    curl -fL --retry 3 --progress-bar -o "$tmp/$1" "$URL/$1" || die "cannot download $URL/$1"
    want=$(awk -v f="$1" '$2 == f { print $1 }' "$tmp/SHA256SUMS")
    have=$( (sha256sum "$tmp/$1" 2>/dev/null || shasum -a 256 "$tmp/$1") | awk '{ print $1 }')
    [ -n "$want" ] && [ "$want" = "$have" ] || die "wrong checksum for $1"
}

install_deb() {
    get "$1"
    sudo=
    [ "$(id -u)" = 0 ] || sudo=sudo
    say "Installing the package with apt"
    $sudo apt-get install -y "$tmp/$1"
}

# Download and unpack, $2 is the path of the program in the archive
unpack() {
    get "$1"
    tar -xzf "$tmp/$1" -C "$tmp"
    new=$("$tmp/$2" --version) || die "this build does not run here, build it with cargo instead (see the README)"
    old=$("$BIN_DIR/terminator-rs" --version 2>/dev/null) || old=
    mkdir -p "$BIN_DIR"
}

# The command is a link into the app
install_app() {
    unpack "$1" "$APP/Contents/MacOS/terminator-rs"
    dir="${APP_DIR:-/Applications}"
    mkdir -p "$dir" 2>/dev/null || true
    [ -w "$dir" ] || dir="$HOME/Applications"
    mkdir -p "$dir"
    rm -rf "${dir:?}/.$APP.new"
    mv "$tmp/$APP" "$dir/.$APP.new"
    rm -rf "${dir:?}/$APP"
    mv "$dir/.$APP.new" "$dir/$APP"
    ln -sf "$dir/$APP/Contents/MacOS/terminator-rs" "$BIN_DIR/terminator-rs"
    report "$dir"
}

install_binary() {
    unpack "$1" terminator-rs
    cp "$tmp/terminator-rs" "$BIN_DIR/.terminator-rs.new"
    chmod 755 "$BIN_DIR/.terminator-rs.new"
    mv -f "$BIN_DIR/.terminator-rs.new" "$BIN_DIR/terminator-rs"
    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$data/applications" "$data/icons/hicolor/scalable/apps"
    sed "s|^Exec=.*|Exec=\"$BIN_DIR/terminator-rs\"|" "$tmp/terminator-rs.desktop" > "$data/applications/terminator-rs.desktop"
    cp "$tmp/terminator-rs.svg" "$data/icons/hicolor/scalable/apps/"
    report "$BIN_DIR"
}

report() {
    if [ -n "$old" ] && [ "$old" != "$new" ]; then
        say "Updated $old to $new in $1"
    else
        say "Installed $new in $1"
    fi
    case ":$PATH:" in
        *":$BIN_DIR:"*) ;;
        *)
            case "${SHELL:-}" in */zsh) rc=.zshrc ;; */bash) rc=.bashrc ;; *) rc=.profile ;; esac
            say "$BIN_DIR is not in your PATH yet. Add it with:"
            say "  echo 'export PATH=\"$BIN_DIR:\$PATH\"' >> ~/$rc"
            ;;
    esac
}

main() {
    command -v curl >/dev/null || die "curl is required"
    case "$(uname -s)" in
        Linux) os=linux menu="the app menu" ;;
        Darwin) os=macos menu=Applications ;;
        *) die "no build for $(uname -s)" ;;
    esac
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 deb=amd64 ;;
        aarch64 | arm64) arch=aarch64 deb=arm64 ;;
        *) die "no build for $(uname -m)" ;;
    esac
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    chmod 755 "$tmp"
    curl -fsSL --retry 3 -o "$tmp/SHA256SUMS" "$URL/SHA256SUMS" || die "cannot download $URL/SHA256SUMS"
    if [ "$os" = macos ]; then
        install_app terminator-rs-macos-universal.tar.gz
    elif command -v apt-get >/dev/null && { [ "$(id -u)" = 0 ] || command -v sudo >/dev/null; }; then
        install_deb "terminator-rs_$deb.deb"
    else
        install_binary "terminator-rs-linux-$arch.tar.gz"
    fi
    say "Start it from $menu or with: terminator-rs"
}

main
