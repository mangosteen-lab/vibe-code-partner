#!/bin/sh
# Uninstalls vbcparter. Saved games and settings are kept unless --purge is given.
#
#   curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/uninstall.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/uninstall.sh | sh -s -- --purge
#
# It removes the copy on your PATH and the one in VCP_INSTALL_DIR
# (default ~/.local/bin).
set -eu

BIN="vbcparter"
# The program's name before it was renamed.
OLD_BIN="doudizhu"
PURGE=0
for arg in "$@"; do
    case "$arg" in
        --purge) PURGE=1 ;;
        *) printf 'uninstall: unknown option %s (use --purge to also delete saved data)\n' "$arg" >&2; exit 1 ;;
    esac
done

say() { printf '%s\n' "$*"; }

state_dir() {
    if [ -n "${VBCPARTER_STATE_DIR:-}" ]; then
        echo "$VBCPARTER_STATE_DIR"
    elif [ -n "${XDG_STATE_HOME:-}" ] && [ "${XDG_STATE_HOME#/}" != "$XDG_STATE_HOME" ]; then
        echo "$XDG_STATE_HOME/$BIN"
    else
        echo "$HOME/.local/state/$BIN"
    fi
}

removed=0
DIR="${VCP_INSTALL_DIR:-$HOME/.local/bin}"
for path in "$DIR/$BIN" "$(command -v "$BIN" 2>/dev/null || true)" \
    "$DIR/$OLD_BIN" "$(command -v "$OLD_BIN" 2>/dev/null || true)"; do
    if [ -n "$path" ] && [ -f "$path" ]; then
        rm -f "$path"
        say "Removed $path"
        removed=1
    fi
done
[ "$removed" = 1 ] || say "$BIN was not found; nothing to remove."

STATE=$(state_dir)
if [ -d "$STATE" ]; then
    if [ "$PURGE" = 1 ]; then
        rm -rf "$STATE"
        say "Deleted saved data in $STATE"
    else
        say "Kept your saved games and settings in $STATE"
        say "(run with --purge to delete them too)"
    fi
fi
