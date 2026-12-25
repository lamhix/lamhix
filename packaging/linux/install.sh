#!/bin/sh
# Install Lamhix for the current user: the program in ~/.local/bin, a menu entry and its
# icon. Run it from the unpacked folder. `./install.sh --uninstall` removes them.
set -e
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
here="$(cd "$(dirname "$0")" && pwd)"

if [ "$1" = "--uninstall" ]; then
    pkill -x lamhix 2>/dev/null || true
    rm -f "$bin/lamhix" "$data/applications/lamhix.desktop" \
        "$data/icons/hicolor/256x256/apps/lamhix.png" "$HOME/.config/autostart/lamhix.desktop"
    echo "Lamhix removed."
    exit 0
fi

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/256x256/apps"
install -m 755 "$here/lamhix" "$bin/lamhix"
install -m 644 "$here/lamhix.desktop" "$data/applications/lamhix.desktop"
install -m 644 "$here/lamhix.png" "$data/icons/hicolor/256x256/apps/lamhix.png"
# The Install buttons of the extension store open lamhix:// links.
update-desktop-database "$data/applications" 2>/dev/null || true
xdg-mime default lamhix.desktop x-scheme-handler/lamhix 2>/dev/null || true
# An update (LAMHIX_UPDATING) leaves start-at-login as you set it.
[ -n "$LAMHIX_UPDATING" ] || "$bin/lamhix" autostart on >/dev/null 2>&1 || true
echo "Lamhix installed in $bin. It starts when you sign in; run 'lamhix' to start it now."
# Desktops have all of this; next to a bare window manager some may be missing.
missing="$(ldd "$bin/lamhix" 2>/dev/null | awk '/not found/ { print $1 }' | sort -u | tr '\n' ' ')"
[ -z "$missing" ] || echo "Note: it can't start before the packages with these are installed: $missing"
if command -v fc-list >/dev/null && [ -z "$(fc-list :lang=und-zsye)" ]; then
    echo "Note: there is no emoji font, so some icons are empty boxes. Install Noto Color Emoji."
fi
if [ -n "$WAYLAND_DISPLAY" ]; then paste=wtype; else paste=xdotool; fi
command -v $paste >/dev/null || echo "Note: install $paste to let Lamhix paste into other apps."
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Note: $bin is not on your PATH." ;;
esac
