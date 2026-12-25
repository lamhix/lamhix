#!/bin/sh
# Install Lamhix for the current user: the program in ~/.local/bin, a menu entry and its
# icon. Run it from the unpacked folder. `./install.sh --uninstall` removes them.
set -e
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
here="$(cd "$(dirname "$0")" && pwd)"

if [ "$1" = "--uninstall" ]; then
    pkill -x lamhix 2>/dev/null || true
    "$bin/lamhix" forget-hotkeys 2>/dev/null || true
    rm -f "$bin/lamhix" "$data/applications/lamhix.desktop" \
        "$data/icons/hicolor/256x256/apps/lamhix.png" "$HOME/.config/autostart/lamhix.desktop"
    echo "Lamhix removed."
    exit 0
fi

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/256x256/apps"
install -m 755 "$here/lamhix" "$bin/lamhix"
# With the whole path: it works off the PATH too, and KDE knows Lamhix by it.
sed "s|^Exec=lamhix|Exec=$bin/lamhix|" "$here/lamhix.desktop" >"$data/applications/lamhix.desktop"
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
case "$missing" in
*libxkbcommon-x11*) echo "      libxkbcommon-x11.so.0 is in the package libxkbcommon-x11 (Arch, Fedora) or libxkbcommon-x11-0." ;;
esac
# Lamhix draws with Vulkan or OpenGL. Mesa has both, also for computers without a graphics card.
drawing=
for file in /usr/share/vulkan/icd.d/*.json /etc/vulkan/icd.d/*.json \
    /usr/share/glvnd/egl_vendor.d/*.json /etc/glvnd/egl_vendor.d/*.json /run/opengl-driver/share/*/*.d/*.json; do
    [ ! -f "$file" ] || drawing=yes
done
[ -n "$drawing" ] || echo "Note: it can't draw its window before a graphics driver is installed: the package is" \
    "mesa-vulkan-drivers (Ubuntu, Debian, Fedora), vulkan-swrast (Arch) or Mesa-libEGL1 (openSUSE)."
[ -n "$WAYLAND_DISPLAY" ] || command -v xdotool >/dev/null ||
    echo "Note: install xdotool to let Lamhix paste into other apps."
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Note: $bin is not on your PATH." ;;
esac
