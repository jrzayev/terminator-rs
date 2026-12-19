#!/bin/sh
# Install or update Terminator RS from a GitHub release.
# VERSION picks a release tag instead of the latest release, for example VERSION=v0.3.0.
# ALLOW_DOWNGRADE=1 replaces a newer installed version without asking.
# BIN_DIR sets where the program goes when no .deb is used (default: ~/.local/bin).
# APP_DIR sets where the macOS app goes (default: /Applications).
set -eu

REPO=https://github.com/jrzayev/terminator-rs/releases
if [ -n "${VERSION:-}" ]; then
    URL="${TERMINATOR_RS_URL:-$REPO/download/$VERSION}"
else
    URL="${TERMINATOR_RS_URL:-$REPO/latest/download}"
fi
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
APP="Terminator RS.app"
downgrade=

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Download a release file and compare it with SHA256SUMS
get() {
    say "Downloading $1"
    curl -fL --retry 3 --progress-bar -o "$tmp/$1" "$URL/$1" || die "cannot download $URL/$1"
    want=$(awk -v f="$1" '{ n = $2; sub(/^\*/, "", n) } n == f { print $1; exit }' "$tmp/SHA256SUMS")
    have=$( (sha256sum "$tmp/$1" 2>/dev/null || shasum -a 256 "$tmp/$1") | awk '{ print $1 }')
    [ -n "$want" ] && [ "$want" = "$have" ] || die "wrong checksum for $1"
}

# The version number in the output of --version, or the whole output if it has none
ver() {
    v=$(printf '%s\n' "$1" | sed -n 's/^[^0-9]*\([0-9][0-9A-Za-z.+~-]*\).*/\1/p' | head -n 1)
    printf '%s\n' "${v:-$1}"
}

# Print -1, 0 or 1 when version $1 is lower than, equal to or higher than version $2
vercmp() {
    awk -v a="$1" -v b="$2" '
    function cmp(x, y,   n, m, i, xa, ya, xn, yn) {
        n = split(x, xa, "."); m = split(y, ya, ".")
        for (i = 1; i <= (n > m ? n : m); i++) {
            xn = (i <= n) ? xa[i] : 0; yn = (i <= m) ? ya[i] : 0
            if (xn ~ /^[0-9]+$/ && yn ~ /^[0-9]+$/) { xn += 0; yn += 0 }
            if (xn < yn) return -1
            if (xn > yn) return 1
        }
        return 0
    }
    BEGIN {
        sub(/^[vV]/, "", a); sub(/^[vV]/, "", b)
        sub(/\+.*/, "", a); sub(/\+.*/, "", b)
        ap = bp = ""
        if (k = index(a, "-")) { ap = substr(a, k + 1); a = substr(a, 1, k - 1) }
        if (k = index(b, "-")) { bp = substr(b, k + 1); b = substr(b, 1, k - 1) }
        r = cmp(a, b)
        # 1.0.0-rc1 comes before 1.0.0
        if (r == 0 && ap != bp) r = (ap == "") ? 1 : (bp == "") ? -1 : cmp(ap, bp)
        print r
    }'
}

# True when version $1 is older than version $2
older() {
    case "$1" in [0-9]*) ;; *) return 1 ;; esac
    case "$2" in [0-9]*) ;; *) return 1 ;; esac
    [ "$(vercmp "$1" "$2")" = -1 ]
}

# Ask before replacing a newer installed version. The script is often piped
# into sh, so the answer is read from the terminal, not from stdin.
confirm_downgrade() {
    say "The installed version $old is newer than $new."
    downgrade=1
    case "${ALLOW_DOWNGRADE:-}" in 1 | [yY] | [yY][eE][sS] | true) return 0 ;; esac
    if ( : </dev/tty ) 2>/dev/null; then
        printf 'Downgrade to %s? [y/N] ' "$new" >/dev/tty
        read -r answer </dev/tty || answer=
        case "$answer" in [yY] | [yY][eE][sS]) return 0 ;; esac
        say "Nothing changed."
        exit 0
    fi
    die "no terminal to ask on, run again with ALLOW_DOWNGRADE=1 to downgrade"
}

install_deb() {
    get "$1"
    file="$tmp/$1"
    pkg=$(dpkg-deb -f "$file" Package)
    new=$(dpkg-deb -f "$file" Version)
    old=$(dpkg-query -W -f='${Status} ${Version}\n' "$pkg" 2>/dev/null | awk '$3 == "installed" { print $4 }') || old=
    allow=
    if [ -n "$old" ] && dpkg --compare-versions "$new" lt "$old"; then
        confirm_downgrade
        allow=--allow-downgrades
    fi
    sudo=
    [ "$(id -u)" = 0 ] || sudo=sudo
    say "Installing the package with apt"
    $sudo apt-get install -y --reinstall $allow "$file"
    report "the system"
}

# Download and unpack, $2 is the path of the program in the archive, $3 is the installed program
unpack() {
    get "$1"
    tar -xzf "$tmp/$1" -C "$tmp"
    [ -f "$tmp/$2" ] || die "release ${VERSION:-} has no ${2%%/*}, pick a newer one"
    new=$("$tmp/$2" --version) || die "this build does not run here, build it with cargo instead (see the README)"
    new=$(ver "$new")
    old=$("$3" --version 2>/dev/null) && old=$(ver "$old") || old=
    if [ -n "$old" ] && older "$new" "$old"; then
        confirm_downgrade
    fi
    mkdir -p "$BIN_DIR"
}

# The command is a link into the app
install_app() {
    dir="${APP_DIR:-/Applications}"
    mkdir -p "$dir" 2>/dev/null || true
    [ -w "$dir" ] || dir="$HOME/Applications"
    mkdir -p "$dir"
    installed="$dir/$APP/Contents/MacOS/terminator-rs"
    [ -x "$installed" ] || installed="$BIN_DIR/terminator-rs"
    unpack "$1" "$APP/Contents/MacOS/terminator-rs" "$installed"
    rm -rf "${dir:?}/.$APP.new"
    mv "$tmp/$APP" "$dir/.$APP.new"
    rm -rf "${dir:?}/$APP"
    mv "$dir/.$APP.new" "$dir/$APP"
    ln -sf "$dir/$APP/Contents/MacOS/terminator-rs" "$BIN_DIR/terminator-rs"
    report "$dir"
    path_hint
}

install_binary() {
    unpack "$1" terminator-rs "$BIN_DIR/terminator-rs"
    cp "$tmp/terminator-rs" "$BIN_DIR/.terminator-rs.new"
    chmod 755 "$BIN_DIR/.terminator-rs.new"
    mv -f "$BIN_DIR/.terminator-rs.new" "$BIN_DIR/terminator-rs"
    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$data/applications" "$data/icons/hicolor/scalable/apps"
    # Point the menu entry at the installed program and keep its arguments.
    # The path is escaped so that | & and \ in it do not break sed.
    exe=$(printf '%s\n' "$BIN_DIR/terminator-rs" | sed 's/[\\|&]/\\&/g')
    sed -e "s|^Exec=[^ ]*|Exec=\"$exe\"|" -e "s|^TryExec=.*|TryExec=$exe|" \
        "$tmp/terminator-rs.desktop" > "$data/applications/terminator-rs.desktop"
    cp "$tmp/terminator-rs.svg" "$data/icons/hicolor/scalable/apps/"
    command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" 2>/dev/null || true
    report "$BIN_DIR"
    path_hint
}

report() {
    if [ -z "$old" ]; then
        say "Installed $new in $1"
    elif [ "$old" = "$new" ]; then
        say "Reinstalled $new in $1"
    elif [ -n "$downgrade" ]; then
        say "Downgraded $old to $new in $1"
    else
        say "Updated $old to $new in $1"
    fi
}

path_hint() {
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
    # Without the second trap, dash and some other shells skip the EXIT trap on Ctrl-C
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 130' HUP INT TERM
    chmod 755 "$tmp"
    curl -fsSL --retry 3 -o "$tmp/SHA256SUMS" "$URL/SHA256SUMS" || die "cannot download $URL/SHA256SUMS"
    if [ "$os" = macos ]; then
        install_app terminator-rs-macos-universal.tar.gz
    elif command -v apt-get >/dev/null && command -v dpkg-deb >/dev/null &&
        { [ "$(id -u)" = 0 ] || command -v sudo >/dev/null; }; then
        install_deb "terminator-rs_$deb.deb"
    else
        install_binary "terminator-rs-linux-$arch.tar.gz"
    fi
    say "Start it from $menu or with: terminator-rs"
}

main
