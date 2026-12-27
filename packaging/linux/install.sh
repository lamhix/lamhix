#!/bin/sh
# Install Lamhix for the current user: the program in ~/.local/bin, a menu entry and its
# icon. Run it from the unpacked folder. `./install.sh --uninstall` removes them.
#
# It is the same on every distribution. It looks which one this is, and which desktop, to
# say what is left to do there; it installs no packages and changes no other settings.
set -e
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
here="$(cd "$(dirname "$0")" && pwd)"

if [ "$1" = "--uninstall" ]; then
    pkill -x lamhix 2>/dev/null || true
    "$bin/lamhix" forget-hotkeys 2>/dev/null || true
    "$bin/lamhix" gnome-extension off 2>/dev/null || true
    rm -f "$bin/lamhix" "$data/applications/lamhix.desktop" \
        "$data/icons/hicolor/256x256/apps/lamhix.png" "$HOME/.config/autostart/lamhix.desktop"
    echo "Lamhix removed."
    exit 0
fi

distribution=; [ ! -r /etc/os-release ] || distribution="$(. /etc/os-release; echo " $ID $ID_LIKE ")"
if [ "$(uname -m)" != x86_64 ]; then
    echo "Lamhix for Linux is x86-64 only for now, and this computer is $(uname -m)." >&2
    exit 1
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
echo "Lamhix installed in $bin."

# What starts it when you sign in: desktops do by themselves, bare window managers don't.
desktop="$XDG_CURRENT_DESKTOP"
[ -n "$desktop" ] || for name in dwm i3 sway Hyprland; do
    ! pgrep -x -u "$(id -u)" "$name" >/dev/null 2>&1 || desktop=$name
done
start="$bin/lamhix --hidden" config="${XDG_CONFIG_HOME:-$HOME/.config}"
by_itself() {
    # systemd does it for some of them, Omarchy for one.
    systemctl --user -q is-active xdg-desktop-autostart.target 2>/dev/null && return
    case "$desktop" in
    i3) command -v dex >/dev/null && grep -qs "^exec.* dex " "$config/i3/config" "$HOME/.i3/config" ;;
    dwm | sway | Hyprland | "") return 1 ;;
    esac
}
add() { # $1 = the file, $2 = the line
    if grep -qsF "$start" "$1"; then echo "It starts when you sign in."; return; fi
    printf 'To start it when you sign in, add this line to %s:\n    %s\n' "$1" "$2"
}
if by_itself; then
    echo "It starts when you sign in."
else
    case "$desktop" in
    i3) file="$config/i3/config"; [ -f "$file" ] || [ ! -f "$HOME/.i3/config" ] || file="$HOME/.i3/config"
        add "$file" "exec --no-startup-id $start" ;;
    sway) add "$config/sway/config" "exec $start" ;;
    Hyprland)
        if [ -f "$config/hypr/hyprland.lua" ]; then
            add "$config/hypr/hyprland.lua" "hl.on(\"hyprland.start\", function() hl.exec_cmd(\"$start\") end)"
        else
            add "$config/hypr/hyprland.conf" "exec-once = $start"
        fi ;;
    dwm) add "$HOME/.xinitrc" "$start &"
        echo "    It goes above the line that starts dwm." ;;
    *) echo "It starts when you sign in to a desktop. A bare window manager needs this in what it starts:"
        echo "    $start" ;;
    esac
fi
case "$desktop" in
dwm) echo "If Alt+Space doesn't open it, dwm has its own use for it: press Ctrl+, in Lamhix to pick another hotkey." ;;
*GNOME*) echo "Alt+Space is taken by GNOME here: press Ctrl+, in Lamhix to pick another hotkey." ;;
esac

# Desktops have all it needs; next to a bare window manager some may be missing.
needs=
missing="$(ldd "$bin/lamhix" 2>&1 | awk '/=> not found/ { print $1 }' | sort -u | tr '\n' ' ')"
case "$missing" in
*libxkbcommon-x11*)
    missing="$(echo "$missing" | sed 's/libxkbcommon-x11[^ ]* *//')"
    case "$distribution" in
    *debian* | *suse*) needs="$needs libxkbcommon-x11-0" ;;
    *) needs="$needs libxkbcommon-x11" ;;
    esac ;;
esac
# Lamhix draws with Vulkan or OpenGL. Mesa has both, also for computers without a graphics card.
drawing=
for file in /usr/share/vulkan/icd.d/*.json /etc/vulkan/icd.d/*.json \
    /usr/share/glvnd/egl_vendor.d/*.json /etc/glvnd/egl_vendor.d/*.json /run/opengl-driver/share/*/*.d/*.json; do
    [ ! -f "$file" ] || drawing=yes
done
if [ -z "$drawing" ]; then
    case "$distribution" in
    *suse*) needs="$needs Mesa-libEGL1" ;;
    *arch*) needs="$needs vulkan-swrast" ;;
    *) needs="$needs mesa-vulkan-drivers" ;;
    esac
fi
# What pastes into other apps on X11.
[ -n "$WAYLAND_DISPLAY" ] || command -v xdotool >/dev/null || needs="$needs xdotool"
case "$distribution" in
*debian*) with="sudo apt install" ;;
*fedora*) with="sudo dnf install" ;;
*suse*) with="sudo zypper install" ;;
*arch*) with="sudo pacman -S" ;;
*) with= ;;
esac
if [ -n "$needs" ] && [ -n "$with" ]; then
    printf 'It needs this from your distribution:\n    %s%s\n' "$with" "$needs"
elif [ -n "$needs" ]; then
    echo "It needs these packages, or what your distribution calls them:$needs"
fi
[ -z "$missing" ] || echo "Note: it can't start before the packages with these are installed: $missing"
if ldd "$bin/lamhix" 2>&1 | grep -q "GLIBC_.* not found"; then
    echo "Note: this system is older than Lamhix can run on. It needs glibc 2.35: Ubuntu 22.04, Debian 12 or newer."
fi
case "$distribution" in
*" nixos "*) echo "Note: NixOS needs nix-ld for it, see docs/linux.md on https://github.com/lamhix/lamhix" ;;
*" alpine "*) echo "Note: it can't run on Alpine, which has musl in place of glibc." ;;
esac
run=lamhix
case ":$PATH:" in
    *":$bin:"*) ;;
    *) run="$bin/lamhix"; echo "Note: $bin is not on your PATH." ;;
esac

# Open it, as the installer on Windows does, in place of one that runs already. It goes on
# when this terminal is closed. (After an update Lamhix does this itself.)
if [ -z "$LAMHIX_UPDATING" ] && pkill -x -u "$(id -u)" lamhix 2>/dev/null; then
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        pgrep -x -u "$(id -u)" lamhix >/dev/null 2>&1 || break
        sleep 0.3
    done
fi
if pgrep -x -u "$(id -u)" lamhix >/dev/null 2>&1; then
    echo "Lamhix is running already: quit it with Ctrl+Q and run '$run' to have this version."
elif [ -z "$LAMHIX_UPDATING" ] && [ -n "$DISPLAY$WAYLAND_DISPLAY" ] && ! ldd "$bin/lamhix" 2>&1 | grep -q "not found"; then
    (cd "$HOME"; nohup "$bin/lamhix" >/dev/null 2>&1 </dev/null &)
    echo "Lamhix is open now. Run '$run' to open it again."
else
    echo "Run '$run' to start it."
fi
