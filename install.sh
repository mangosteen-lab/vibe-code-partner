#!/bin/sh
# Installs vbcparter from https://github.com/mangosteen-lab/vibe-code-partner
#
#   curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/install.sh | sh
#
# Settings, as environment variables:
#   VCP_INSTALL_DIR  where the program goes (default: ~/.local/bin)
#   VCP_VERSION      a release tag such as v0.1.0 (default: the latest release)
#   VCP_FROM_SOURCE  set to 1 to build with cargo instead of downloading
set -eu

REPO="mangosteen-lab/vibe-code-partner"
BIN="vbcparter"
# The program's name before it was renamed; an old copy is removed.
OLD_BIN="doudizhu"
INSTALL_DIR="${VCP_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${VCP_VERSION:-latest}"

say() { printf '%s\n' "$*"; }
fail() { printf 'install: %s\n' "$*" >&2; exit 1; }

download() { # url file [quiet]
    if command -v curl >/dev/null 2>&1; then
        if [ -n "${3:-}" ]; then
            curl -fsL --retry 3 -o "$2" "$1" 2>/dev/null
        else
            curl -fsSL --retry 3 -o "$2" "$1"
        fi
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        fail "curl or wget is needed"
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        echo ""
    fi
}

target() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$arch" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) return 1 ;;
    esac
    case "$os" in
        Linux) echo "$arch-unknown-linux-musl" ;;
        Darwin) echo "$arch-apple-darwin" ;;
        *) return 1 ;;
    esac
}

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT INT TERM

from_release() {
    target=$(target) || return 1
    asset="$BIN-$target.tar.gz"
    if [ "$VERSION" = latest ]; then
        base="https://github.com/$REPO/releases/latest/download"
    else
        base="https://github.com/$REPO/releases/download/$VERSION"
    fi
    say "Downloading $asset ($VERSION)..."
    download "$base/$asset" "$TMP/$asset" || return 1
    if download "$base/$asset.sha256" "$TMP/$asset.sha256" quiet; then
        expected=$(cut -d ' ' -f 1 <"$TMP/$asset.sha256")
        actual=$(sha256 "$TMP/$asset")
        if [ -z "$actual" ]; then
            say "Note: no sha256sum or shasum here, so the download was not verified."
        elif [ "$expected" != "$actual" ]; then
            fail "checksum mismatch for $asset; nothing was installed"
        fi
    else
        say "Note: could not fetch $asset.sha256, so the download was not verified."
    fi
    tar -xzf "$TMP/$asset" -C "$TMP"
    [ -f "$TMP/$BIN" ] || fail "$asset does not contain $BIN"
}

from_source() {
    command -v cargo >/dev/null 2>&1 ||
        fail "no prebuilt binary for $(uname -s) $(uname -m), and cargo is not installed (see https://rustup.rs)"
    say "Building from source with cargo (this takes a few minutes)..."
    if [ "$VERSION" = latest ]; then
        cargo install --locked --git "https://github.com/$REPO" --root "$TMP/cargo" "$BIN"
    else
        cargo install --locked --git "https://github.com/$REPO" --tag "$VERSION" --root "$TMP/cargo" "$BIN"
    fi
    cp "$TMP/cargo/bin/$BIN" "$TMP/$BIN"
}

if [ "${VCP_FROM_SOURCE:-0}" = 1 ]; then
    from_source
elif ! from_release; then
    say "No prebuilt binary could be downloaded."
    from_source
fi

mkdir -p "$INSTALL_DIR"
# Replace by renaming, so a copy that is running keeps working.
cp "$TMP/$BIN" "$INSTALL_DIR/.$BIN.new"
chmod 755 "$INSTALL_DIR/.$BIN.new"
mv -f "$INSTALL_DIR/.$BIN.new" "$INSTALL_DIR/$BIN"
if [ -f "$INSTALL_DIR/$OLD_BIN" ]; then
    rm -f "$INSTALL_DIR/$OLD_BIN"
    say "Removed the old $INSTALL_DIR/$OLD_BIN (now called $BIN; saved games carry over)."
fi

say "Installed $("$INSTALL_DIR/$BIN" --version) to $INSTALL_DIR/$BIN"
case ":$PATH:" in
    *":$INSTALL_DIR:"*) say "Run it with: $BIN    (work mode: $BIN --work)" ;;
    *)
        say ""
        say "$INSTALL_DIR is not on your PATH. Add this line to your shell profile:"
        say "  export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac
