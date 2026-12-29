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
export OUT=/out PATH="$HOME/.local/bin:$PATH"
mkdir -p target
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
# The editor that every image has. xdg-open needs more of each desktop than is installed.
export TEXT_EDITOR=mousepad

case "$desktop" in
i3 | dwm | xfce)
    # With small pixels, as a laptop.
    Xvfb :9 -screen 0 1280x1024x24 -dpi 144 >/out/screen.log 2>&1 &
    export DISPLAY=:9 XDG_SESSION_TYPE=x11
    for _ in 1 2 3 4 5 6 7 8 9 10; do xdotool getdisplaygeometry >/dev/null 2>&1 && break; sleep 0.5; done
    ;;&
i3) mkdir -p "$HOME/.config/i3"; echo 'font pango:monospace 10' >"$HOME/.config/i3/config"; i3 >/out/desktop.log 2>&1 & ;;
dwm) dwm >/out/desktop.log 2>&1 & ;;
xfce) export XDG_CURRENT_DESKTOP=XFCE; xfce4-session >/out/desktop.log 2>&1 & ;;
sway)
    mkdir -p "$HOME/.config/sway"
    printf 'output HEADLESS-1 resolution 1600x1000\nxwayland disable\n' >"$HOME/.config/sway/config"
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman XDG_CURRENT_DESKTOP=sway \
        sway >/out/desktop.log 2>&1 &
    ;;
hyprland)
    # On the card and the screen of vm.sh.
    XDG_CURRENT_DESKTOP=Hyprland Hyprland >/out/desktop.log 2>&1 &
    ;;
kde)
    # With the prefix KDE finds its list of apps, and in it who may press keys.
    export XDG_MENU_PREFIX=plasma- QT_QPA_PLATFORM=wayland KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 XDG_CURRENT_DESKTOP=KDE
    # KDE takes keys only from programs whose menu entry asks for it: the test's keyboard is one.
    printf '[Desktop Entry]\nType=Application\nName=Test keyboard\nExec=%s\nX-KDE-Wayland-Interfaces=org_kde_kwin_fake_input\n' \
        "$(readlink -f /usr/bin/python3)" >"$HOME/.local/share/applications/keyboard.desktop"
    kwin_wayland --virtual --width 1600 --height 1000 --no-lockscreen --socket wayland-9 >/out/desktop.log 2>&1 &
    ;;
gnome)
    export XDG_CURRENT_DESKTOP=GNOME
    # The portal that lets an app press keys wants it.
    (pipewire & sleep 0.7; wireplumber) >/out/pipewire.log 2>&1 &
    # What Enter does on "Allow Lamhix to see your windows", here before GNOME starts.
    "$LAMHIX" gnome-extension on >/out/extension.log 2>&1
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
[ "$desktop" != sway ] || export SWAYSOCK="$(find "$XDG_RUNTIME_DIR" -name 'sway-ipc.*' | head -1)"
sleep 4
if [ "$desktop" = gnome ]; then
    # What a session of GNOME has besides the shell: X11 apps, custom shortcuts, portals.
    export DISPLAY=":$(grep -oP 'public X11 display :\K[0-9]+' /out/desktop.log)"
    export XAUTHORITY="$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* | head -1)"
    # Those that came with the shell didn't know the screen yet.
    pkill -f xdg-desktop-portal
    dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
    keys=$(ls /usr/lib/gsd-media-keys /usr/libexec/gsd-media-keys /usr/libexec/gnome-settings-daemon-*/gsd-media-keys 2>/dev/null | head -1)
    "$keys" >/out/media-keys.log 2>&1 &
fi
if ! kill -0 $session 2>/dev/null || { [ -z "${DISPLAY:-}" ] && [ -z "$WAYLAND_DISPLAY" ]; }; then
    say SKIP "desktop" "$desktop doesn't start here: $(grep -v '^$' /out/desktop.log | tail -1)"
    exit 0
fi
[ "$desktop" != hyprland ] || export HYPRLAND_INSTANCE_SIGNATURE="$(ls "$XDG_RUNTIME_DIR/hypr" | head -1)"
say OK "desktop" "$desktop runs"
# What the installer says is left to do, now that a desktop runs.
sh /tmp/lamhix-linux-x86_64/install.sh >/out/install.log 2>&1
case "$desktop" in
i3) hint="exec --no-startup-id $LAMHIX --hidden" ;;
sway) hint="exec $LAMHIX --hidden" ;;
dwm) hint="$LAMHIX --hidden &" ;;
hyprland) hint="$LAMHIX --hidden" ;;
*) hint="It starts when you sign in." ;;
esac
if grep -qF -- "$hint" /out/install.log; then say OK "after installing" "it says how $desktop starts Lamhix"
else say FAIL "after installing" "no '$hint' in install.log"; fi
# It opens Lamhix, which would answer in place of the test copy: it goes again.
for _ in 1 2 3 4 5 6 7 8 9 10; do pgrep -x lamhix >/dev/null && break; sleep 0.5; done
sleep 2
pgrep -x lamhix >/dev/null && say OK "opens by itself" "once it is installed" \
    || say FAIL "opens by itself" "it isn't running: $(tail -1 /out/install.log)"
# Installed once more, the new one takes the place of the one that runs.
before=$(pgrep -x lamhix); sh /tmp/lamhix-linux-x86_64/install.sh >/out/install-again.log 2>&1; sleep 3
after=$(pgrep -x lamhix)
[ -n "$after" ] && [ "$after" != "$before" ] && say OK "installed again" "the new one runs" \
    || say FAIL "installed again" "was $before, is $after: $(tail -1 /out/install-again.log)"
pkill -x lamhix; sleep 1; "$LAMHIX" forget-hotkeys >/dev/null 2>&1
# The keys come from a keyboard that stays, as a real one does, and what isn't sway takes
# pictures in its own way.
mkdir -p "$HOME/bin"; export PATH="$HOME/bin:$PATH"
tool() { # $1 = its name, $2 = what runs in its place
    printf '#!/bin/sh\nexec %s\n' "$2" >"$HOME/bin/$1"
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

# Nobody is here to answer when GNOME asks whether Lamhix may press keys.
export ANSWER_GNOME=1

# An app for run-features.sh to give a hotkey: it only writes a file.
export PROBE=/tmp/probe-opened
printf '[Desktop Entry]\nType=Application\nName=Hotkey Probe\nExec=touch %s\n' "$PROBE" \
    >"$HOME/.local/share/applications/hotkey-probe.desktop"
# One of Flatpak's, whose folder a bare window manager says nothing of, in an old encoding.
flatpak="$HOME/.local/share/flatpak/exports/share/applications"
mkdir -p "$flatpak"
printf '[Desktop Entry]\nType=Application\nName=Flatpak Probe\nComment=Caf\351\nExec=true\n' >"$flatpak/probe.desktop"
# Two that were only unpacked: one by JetBrains, and one whose program is named as its folder.
mkdir -p "$HOME/opt/Editor/bin" "$HOME/opt/Unpacked"
printf '{"name": "JetBrains Probe", "launch": [{"os": "Linux", "launcherPath": "bin/editor"}]}' >"$HOME/opt/Editor/product-info.json"
for file in Editor/bin/editor Unpacked/unpacked; do printf '#!/bin/sh\n' >"$HOME/opt/$file"; chmod +x "$HOME/opt/$file"; done

# What the first start on a new computer looks like, from the menu entry's command.
LAMHIX_INSTANCE=first RUST_LOG=lamhix=debug "$LAMHIX" >/dev/null 2>/out/first.log & first=$!
for _ in $(seq 40); do grep -q "first frame" /out/first.log && break; sleep 0.25; done
if grep -q "first frame" /out/first.log; then say OK "it opens" "$(grep -o 'first frame: .*' /out/first.log | head -1)"
else say FAIL "it opens" "$(tail -1 /out/first.log)"; fi
if [ -n "${WAYLAND_DISPLAY:-}" ]; then sleep 1; grim /out/first.png; else sleep 1; maim /out/first.png; fi 2>>/out/first.log
kill $first 2>/dev/null
found() { grep -q "\"name\":\"$1\"" "${XDG_CACHE_HOME:-$HOME/.cache}/lamhix/apps.json"; }
found "Flatpak Probe" && say OK "apps of Flatpak" "found" || say FAIL "apps of Flatpak" "not in apps.json"
found Probe && found Unpacked && say OK "unpacked apps" "found" || say FAIL "unpacked apps" "not both in apps.json"
# As Xft.dpi says, and without it a quarter larger on a screen with pixels this small. (Some
# made-up screens say 339 millimetres whatever they are told.)
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    size() { grep -o "window at .*" "$1" | tail -1 | sed 's/.* scale //'; }
    dpi=$(xrdb -query 2>/dev/null | sed -n 's/^Xft.dpi:[[:space:]]*//p')
    grep -q "millimetres: 339" /out/first.log && usual=96 || usual=120
    should=$(awk "BEGIN { print ${dpi:-$usual} / 96 }")
    [ "$(size /out/first.log)" = "$should" ] && say OK "its size" "scale $should" || say FAIL "its size" "scale $(size /out/first.log), not $should"
    if command -v xrdb >/dev/null; then
        echo "Xft.dpi: 144" | xrdb -merge
        LAMHIX_INSTANCE=large RUST_LOG=lamhix=debug "$LAMHIX" >/dev/null 2>/out/large.log & large=$!
        for _ in $(seq 40); do grep -q "first frame" /out/large.log && break; sleep 0.25; done
        kill $large 2>/dev/null
        [ "$(size /out/large.log)" = 1.5 ] && say OK "larger with Xft.dpi" "scale 1.5" || say FAIL "larger with Xft.dpi" "scale $(size /out/large.log), not 1.5"
        if [ -n "$dpi" ]; then echo "Xft.dpi: $dpi" | xrdb -merge; else echo "Xft.dpi:" | xrdb -remove; fi
    fi
fi
# Who leaves the tour to use Lamhix doesn't get it again at the next start.
tour() { LAMHIX_INSTANCE=tour LAMHIX_WELCOME=1 RUST_LOG=lamhix=debug "$LAMHIX" >/dev/null 2>"/out/tour-$1.log" & }
tour first; tour=$!
for _ in $(seq 40); do grep -q "first frame" /out/tour-first.log && break; sleep 0.25; done
LAMHIX_INSTANCE=tour "$LAMHIX" search files; sleep 1; kill $tour 2>/dev/null; sleep 0.5
tour again; tour=$!
for _ in $(seq 40); do grep -q "welcome: " /out/tour-again.log && break; sleep 0.25; done
kill $tour 2>/dev/null
if grep -q "welcome: Tour" /out/tour-first.log && grep -q "welcome: Nothing" /out/tour-again.log; then say OK "the tour" "shown once"
else say FAIL "the tour" "$(grep -ho "welcome: .*" /out/tour-first.log /out/tour-again.log | paste -sd ' ' -)"; fi
# Without a settings file.
if grep -q "clipboard history is on" /out/tour-first.log; then say OK "clipboard history" "on from the start"
else say FAIL "clipboard history" "$(grep -o "clipboard history is .*" /out/tour-first.log)"; fi

part() { # $1 = its name, $2 = the script
    timeout 420 bash "scripts/test/unix/$2" >"/out/$1.txt" 2>&1
    grep -E "^(OK|FAIL|SKIP|STOP) " "/out/$1.txt" >>"$checks"
}
wanted() { case " ${PARTS:-$1} " in *" $1 "*) return 0 ;; esac; return 1; }
if wanted visual; then
    part visual run-visual.sh
    passed=$(grep "^Checks:" /out/visual.txt | sed 's/ Screenshots.*//')
    case "$passed" in
    "") say FAIL "searches" "$(tail -1 /out/visual.txt)" ;;
    *) if grep -q "^FAIL " /out/visual.txt; then say FAIL "searches" "$passed"; else say OK "searches" "$passed"; fi ;;
    esac
fi
if $keys; then
    ! wanted keys || part keys run-interactive.sh
    ! wanted features || part features run-features.sh
    # The editor is still open from pasting into it.
    pkill -x mousepad; sleep 1
    ! wanted ai || part ai run-ai.sh
    pkill -x mousepad; sleep 1
    ! wanted windows || part windows run-windows.sh
    pkill -x mousepad; sleep 1
    ! wanted places || part places run-places.sh
    ! wanted undo || part undo run-undo.sh
    ! wanted tasks || part tasks run-tasks.sh
    ! wanted settings || part settings run-settings.sh
    ! wanted convert || part convert run-convert.sh
else
    say SKIP "keys" "$desktop takes none from a program: $(tail -1 /out/keys.log)"
fi
kill $session 2>/dev/null
grep -c "^FAIL" "$checks"
