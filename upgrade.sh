#!/bin/sh
# Upgrades vbcparter to the latest release, if a newer one is out.
#
#   curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/upgrade.sh | sh
#
# It upgrades the copy on your PATH, or the one in VCP_INSTALL_DIR
# (default ~/.local/bin). Set VCP_FORCE=1 to reinstall even when up to date.
set -eu

REPO="mangosteen-lab/vibe-code-partner"
BIN="vbcparter"
RAW="https://raw.githubusercontent.com/$REPO/main"

say() { printf '%s\n' "$*"; }
fail() { printf 'upgrade: %s\n' "$*" >&2; exit 1; }

fetch() { # url, to standard output
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 3 "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O - "$1"
    else
        fail "curl or wget is needed"
    fi
}

# The program's name before it was renamed; such a copy is upgraded too.
OLD_BIN="doudizhu"

if [ -n "${VCP_INSTALL_DIR:-}" ]; then
    INSTALL_DIR="$VCP_INSTALL_DIR"
elif current_path=$(command -v "$BIN" 2>/dev/null) && [ -n "$current_path" ]; then
    INSTALL_DIR=$(dirname "$current_path")
elif old_path=$(command -v "$OLD_BIN" 2>/dev/null) && [ -n "$old_path" ]; then
    INSTALL_DIR=$(dirname "$old_path")
else
    INSTALL_DIR="$HOME/.local/bin"
fi

current=""
if [ -x "$INSTALL_DIR/$BIN" ]; then
    current=$("$INSTALL_DIR/$BIN" --version 2>/dev/null | awk '{print $2}') || current=""
elif [ -x "$INSTALL_DIR/$OLD_BIN" ]; then
    say "Found $INSTALL_DIR/$OLD_BIN, the program's earlier name; it will be replaced by $BIN."
else
    fail "$BIN is not installed in $INSTALL_DIR; install it with:
  curl -fsSL $RAW/install.sh | sh"
fi

latest=$(fetch "https://api.github.com/repos/$REPO/releases/latest" |
    sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
[ -n "$latest" ] || fail "could not find the latest release of $REPO"

if [ "v$current" = "$latest" ] && [ "${VCP_FORCE:-0}" != 1 ]; then
    say "$BIN $current is already the latest version."
    exit 0
fi

say "Upgrading $BIN ${current:-(unknown version)} to ${latest#v}..."
fetch "$RAW/install.sh" | VCP_INSTALL_DIR="$INSTALL_DIR" VCP_VERSION="$latest" sh
say "Your games, settings and work mode layout are kept."
