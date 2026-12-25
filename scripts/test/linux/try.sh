#!/usr/bin/env bash
# Inside a container of setup.sh, as an ordinary user: installs the archive of build.sh the
# way people do, starts the desktop $1 on a screen that is only in memory, and runs the
# checks of scripts/test/unix on it. The archive and the source are in /in, what comes out
# goes to /out: a line for each check in checks.txt, pictures, logs.
set -uo pipefail
desktop=$1
# A busy computer sometimes fails to hand a container the files.
for _ in 1 2 3 4 5; do
    rm -rf "$HOME/src"
    cp -r /in/src "$HOME/src" && cp /in/lamhix-linux-x86_64.tar.gz /tmp/ && gzip -t /tmp/lamhix-linux-x86_64.tar.gz && break
    sleep 5
done
cd "$HOME/src"
export OUT=/out XDG_RUNTIME_DIR="/tmp/run-ann" PATH="$HOME/.local/bin:$PATH"
mkdir -p "$XDG_RUNTIME_DIR" target; chmod 700 "$XDG_RUNTIME_DIR"
checks=/out/checks.txt; : >"$checks"
say() { printf '%-5s %-22s %s\n' "$1" "$2" "$3" | tee -a "$checks"; }

tar xzf /tmp/lamhix-linux-x86_64.tar.gz -C /tmp
missing=$(ldd /tmp/lamhix-linux-x86_64/lamhix 2>&1 | grep -E "not found" | sort -u | sed 's/^[[:space:]]*//' | paste -sd ';' -)
[ -z "$missing" ] && say OK "libraries" "all there" || say FAIL "libraries" "$missing"
sh /tmp/lamhix-linux-x86_64/install.sh >/out/install.log 2>&1
[ -x "$HOME/.local/bin/lamhix" ] && [ -f "$HOME/.local/share/applications/lamhix.desktop" ] \
    && say OK "install.sh" "in ~/.local/bin, with a menu entry" || say FAIL "install.sh" "$(tail -1 /out/install.log)"
[ "$(xdg-mime query default x-scheme-handler/lamhix 2>/dev/null)" = lamhix.desktop ] \
    && say OK "links of the store" "lamhix:// opens Lamhix" || say FAIL "links of the store" "xdg-mime says: $(xdg-mime query default x-scheme-handler/lamhix 2>&1 | head -1)"
export LAMHIX="$HOME/.local/bin/lamhix"

# Mesa's way to pick a graphics card crashes on the one that Docker has on Windows.
export NODEVICE_SELECT=1
# Text files open in an editor that every image has.
mkdir -p "$HOME/.config"
printf '[Default Applications]\ntext/plain=org.xfce.mousepad.desktop\n' >>"$HOME/.config/mimeapps.list"

case "$desktop" in
i3 | dwm | xfce)
    Xvfb :9 -screen 0 1280x1024x24 >/out/screen.log 2>&1 &
    export DISPLAY=:9 XDG_SESSION_TYPE=x11
    for _ in 1 2 3 4 5 6 7 8 9 10; do xdotool getdisplaygeometry >/dev/null 2>&1 && break; sleep 0.5; done
    ;;&
i3) mkdir -p "$HOME/.config/i3"; echo 'font pango:monospace 10' >"$HOME/.config/i3/config"; i3 >/out/desktop.log 2>&1 & ;;
dwm) dwm >/out/desktop.log 2>&1 & ;;
xfce) XDG_CURRENT_DESKTOP=XFCE xfce4-session >/out/desktop.log 2>&1 & ;;
sway)
    mkdir -p "$HOME/.config/sway"
    printf 'output HEADLESS-1 resolution 1600x1000\nxwayland disable\n' >"$HOME/.config/sway/config"
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman XDG_CURRENT_DESKTOP=sway \
        sway >/out/desktop.log 2>&1 &
    ;;
hyprland)
    # It needs a graphics device or another desktop to be a window of.
    mkdir -p "$HOME/.config/hypr"
    export HYPRLAND_NO_CRASHREPORTER=1 HYPRLAND_NO_SD_NOTIFY=1
    QT_QPA_PLATFORM=wayland kwin_wayland --virtual --width 1600 --height 1000 --no-lockscreen --socket outer >/out/outer.log 2>&1 &
    sleep 4
    WAYLAND_DISPLAY=outer XDG_CURRENT_DESKTOP=Hyprland Hyprland >/out/desktop.log 2>&1 &
    ;;
kde)
    export QT_QPA_PLATFORM=wayland KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 XDG_CURRENT_DESKTOP=KDE
    kwin_wayland --virtual --width 1600 --height 1000 --no-lockscreen --socket wayland-9 >/out/desktop.log 2>&1 &
    ;;
gnome)
    export XDG_CURRENT_DESKTOP=GNOME
    gnome-shell --headless --unsafe-mode --virtual-monitor 1600x1000 --wayland-display wayland-9 >/out/desktop.log 2>&1 &
    ;;
esac
session=$!
case "$desktop" in sway | hyprland | kde | gnome)
    for _ in $(seq 60); do
        socket=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'wayland-*' -type s | head -1)
        [ -n "$socket" ] && break
        sleep 0.5
    done
    export WAYLAND_DISPLAY="${socket##*/}" XDG_SESSION_TYPE=wayland; unset DISPLAY ;;
esac
sleep 4
if ! kill -0 $session 2>/dev/null || { [ -z "${DISPLAY:-}" ] && [ -z "$WAYLAND_DISPLAY" ]; }; then
    say SKIP "desktop" "$desktop doesn't start here: $(grep -v '^$' /out/desktop.log | tail -1)"
    exit 0
fi
if [ "$desktop" = hyprland ]; then
    export HYPRLAND_INSTANCE_SIGNATURE="$(ls "$XDG_RUNTIME_DIR/hypr" | head -1)"
    if hyprctl monitors | grep -q "[[:space:]]0x0@"; then
        say SKIP "desktop" "hyprland runs, but draws nothing without a real graphics card"
        exit 0
    fi
fi
say OK "desktop" "$desktop runs"
# The keys come from a keyboard that stays, as a real one does, and what isn't sway takes
# pictures in its own way. Lamhix itself gets the wtype that people have.
mkdir -p "$HOME/bin"; export PATH="$HOME/bin:$PATH"
tool() { # $1 = its name, $2 = what runs in its place
    printf '#!/bin/sh\n[ "$(cat /proc/$PPID/comm)" != lamhix ] || exec /usr/bin/%s "$@"\nexec %s\n' "$1" "$2" >"$HOME/bin/$1"
    chmod +x "$HOME/bin/$1"
}
tools=$PWD/scripts/test/linux
keys=true
case "$desktop" in
sway | hyprland | kde | gnome)
    python3 "$tools/keyboard.py" serve 2>/out/keyboard.log &
    tool wtype "python3 $tools/keyboard.py \"\$@\""
    sleep 1
    ;;&
kde) tool grim 'spectacle -b -n -f -o "$1"' ;;
gnome)
    shell=org.gnome.Shell.Screenshot
    tool grim "gdbus call --session --dest $shell --object-path /${shell//./\/} --method $shell.Screenshot false false \"\$1\""
    ;;
esac
if [ -n "${WAYLAND_DISPLAY:-}" ] && ! wtype -k Escape 2>/out/keys.log; then keys=false; fi

# What the first start on a new computer looks like, from the menu entry's command.
LAMHIX_INSTANCE=first RUST_LOG=lamhix=debug "$LAMHIX" >/dev/null 2>/out/first.log & first=$!
for _ in $(seq 40); do grep -q "first frame" /out/first.log && break; sleep 0.25; done
if grep -q "first frame" /out/first.log; then say OK "it opens" "$(grep -o 'first frame: .*' /out/first.log | head -1)"
else say FAIL "it opens" "$(tail -1 /out/first.log)"; fi
if [ -n "${WAYLAND_DISPLAY:-}" ]; then sleep 1; grim /out/first.png; else sleep 1; maim /out/first.png; fi 2>>/out/first.log
kill $first 2>/dev/null

part() { # $1 = its name, $2 = the script
    timeout 420 bash "scripts/test/unix/$2" >"/out/$1.txt" 2>&1
    grep -E "^(OK|FAIL|SKIP|STOP) " "/out/$1.txt" >>"$checks"
}
part visual run-visual.sh
grep "^Checks:" /out/visual.txt | sed 's/ Screenshots.*//; s/^/OK    searches               /' >>"$checks"
if $keys; then
    part keys run-interactive.sh
    part features run-features.sh
else
    say SKIP "keys" "$desktop takes none from a program: $(tail -1 /out/keys.log)"
fi
kill $session 2>/dev/null
grep -c "^FAIL" "$checks"
