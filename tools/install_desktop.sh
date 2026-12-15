#!/bin/bash
# Puts Lode Runner in the desktop's app menu, for this user: its menu entry
# (from packaging/linux) and icon (from packaging/icon.png), pointing at the
# `loderunner` binary installed by tools/install.sh. For Linux and other systems
# with freedesktop menus; rerun after installing a new version.
# On a Mac, use tools/make_mac_app.sh.
set -euo pipefail

if [ "$(uname -s)" = "Darwin" ]; then
    echo "On a Mac, use tools/make_mac_app.sh instead." >&2
    exit 1
fi

cd "$(dirname "$0")/.."
# The menu may not search ~/.cargo/bin, so the entry names the program's full path.
bin=$(command -v loderunner || true)
if [ -z "$bin" ] && [ -x "${CARGO_HOME:-$HOME/.cargo}/bin/loderunner" ]; then
    bin="${CARGO_HOME:-$HOME/.cargo}/bin/loderunner"
fi
if [ -z "$bin" ]; then
    echo "loderunner isn't installed yet; run tools/install.sh first." >&2
    exit 1
fi

data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -D -m 644 packaging/icon.png "$data/icons/hicolor/512x512/apps/loderunner.png"
mkdir -p "$data/applications"
sed "s|^Exec=[^ ]*|Exec=$bin|" packaging/linux/io.github.jwindberg.LodeRunner.desktop \
    > "$data/applications/io.github.jwindberg.LodeRunner.desktop"

# So menus notice the new entry and icon right away.
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$data/applications" || true
fi
if command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -t "$data/icons/hicolor" || true
fi
echo "Lode Runner is in the app menu, running $bin."
