#!/usr/bin/env bash
# Placing windows on Linux and macOS: by name, by hotkey (and again for the next size), on
# the squares, with the mouse while keys are held, minimized, full screen, on another
# desktop. It opens a text editor (Mousepad, on a Mac TextEdit) on a file of its own. About a
# minute.
#
# Leave the keyboard and the mouse alone while it runs. It needs the tools of
# run-interactive.sh; macOS: Accessibility for the terminal and for the tested copy.
set -uo pipefail
source "$(dirname "$0")/common.sh"
mac=false; [ "$(uname)" = Darwin ] && mac=true
if ! $mac; then
    command -v mousepad >/dev/null || { result SKIP "places" "Mousepad isn't installed"; exit 0; }
    ! pgrep -x mousepad >/dev/null || { result SKIP "places" "Mousepad is open"; exit 0; }
fi
one_run_at_a_time
log="$out/lamhix-places.log"
files="$out/places"; rm -rf "$files"; mkdir -p "$files"
echo "This window is moved around by a test." >"$files/moved.txt"
start_lamhix "$log"
{
    printf 'mouse_keys = "Ctrl+Alt"\n'
    cat "$test_settings"
    printf '\n[hotkeys]\n"layout:left" = "Ctrl+Alt+Shift+F7"\n[places]\n"Far Corner" = "90 90 10 10"\n'
} >"$test_settings.new"
mv "$test_settings.new" "$test_settings"
"$exe" search ""; sleep 1; "$exe" hide

finish() {
    "$exe" hide; pkill -f -- "$exe --hidden"
    if $mac; then osascript -e 'tell application "TextEdit" to close (every document whose name is "moved.txt") saving no' >/dev/null 2>&1
    else pkill -x mousepad; fi
    [ $fails = 0 ]; exit
}
if $mac; then open -a TextEdit "$files/moved.txt"; else mousepad "$files/moved.txt" >/dev/null 2>&1 & fi
sleep 3
dwm=false; pgrep -x dwm >/dev/null && dwm=true
# Out of its layout: dwm moves what floats.
! $dwm || { xdotool key alt+shift+space; sleep 0.5; }

lines() { grep -cE "window (moved|minimized|full screen|back in)|could not move" "$log"; }
# What became of the last one, once there is a line more than $1.
told() {
    local i
    for ((i = 0; i < 25; i++)); do [ "$(lines)" -gt "$1" ] && break; sleep 0.2; done
    [ "$(lines)" -gt "$1" ] && grep -E "window (moved|minimized|full screen|back in)|could not move" "$log" | tail -1 | sed 's/^\[[^]]*\] //'
}
by_name() { # $1 = what to type; sets $line
    local before; before=$(lines)
    "$exe" hide; sleep 0.3; "$exe" search "$1"; sleep 0.8; press Return
    line=$(told "$before")
}
numbers() { sed 's/.*is Rect { x: \(-*[0-9]*\), y: \(-*[0-9]*\), width: \([0-9]*\), height: \([0-9]*\).*/\1 \2 \3 \4/' <<<"$line"; }
wide=0; high=0
# Where it is, in percent of the maximized window: left top width height, one off at most.
check() { # $1 = name, $2 = the four numbers
    local is; is=$(numbers | awk -v x="$left" -v y="$top" -v w="$wide" -v h="$high" \
        'NF == 4 && w > 0 { printf "%.0f %.0f %.0f %.0f", ($1 - x) * 100 / w, ($2 - y) * 100 / h, $3 * 100 / w, $4 * 100 / h }')
    if [[ "$line" == *"moved: true"* ]] && awk -v a="$is" -v b="$2" 'BEGIN { split(a, p, " "); split(b, q, " ");
        for (i = 1; i <= 4; i++) { d = p[i] - q[i]; if (d > 1.5 || d < -1.5) exit 1 } }'; then result OK "$1" "$is percent"
    else result FAIL "$1" "is ${is:-?}, wanted $2 percent: ${line:-nothing in the log}"; fi
}

by_name "maximize window"
[[ "$line" == *"moved: true"* ]] || { result FAIL "maximize" "${line:-nothing in the log}"; finish; }
read -r left top wide high <<<"$(numbers)"
result OK "maximize" "$left $top $wide $high"
by_name "left half"; check "left half" "0 0 50 100"
by_name "center third"; check "center third" "33 0 33 100"
# Smaller than the editor can be: it still ends where the screen does.
by_name "far corner"
if numbers | awk -v x="$left" -v y="$top" -v w="$wide" -v h="$high" 'NF != 4 { exit 1 }
    { right = $1 + $3 - x - w; bottom = $2 + $4 - y - h; exit !(right * right <= 100 && bottom * bottom <= 100) }'
then result OK "larger than its place" "$(numbers), at the edges"; else result FAIL "larger than its place" "${line:-nothing in the log}"; fi
by_name "bottom right"; check "a corner" "50 50 50 50"
by_name "restore window"
[[ "$line" == *"moved: true"* || "$line" == *"back in the layout"* ]] && result OK "restore" "$line" || result FAIL "restore" "${line:-nothing in the log}"
if [[ "$line" == *"moved: true"* ]]; then
    was=$(numbers); by_name "left half"; by_name "undo last"
    awk -v a="$was" -v b="$(numbers)" 'BEGIN { if (split(a, p, " ") != 4 || split(b, q, " ") != 4) exit 1
        for (i = 1; i <= 4; i++) { d = p[i] - q[i]; if (d > 4 || d < -4) exit 1 } }' \
        && grep -q "undone: Moved a window: left half" "$log" && result OK "undo" "$(numbers)" || result FAIL "undo" "it was at $was: $line"
fi

if grep -q "no hotkeys on this desktop" "$log"; then
    result SKIP "its hotkey" "apps can't have them on this desktop"
else
    by_name "right half"
    for size in 50 67 33; do
        before=$(lines); chord F7; line=$(told "$before"); check "its hotkey, $size percent" "0 0 $size 100"
    done
fi

by_name "place window on grid" # there is no line before the squares are chosen
capture "$out/places-grid.png" "$log" 2>/dev/null
before=$(lines); press Right Right Return; line=$(told "$before")
[[ "$line" == *"moved: true"* ]] && result OK "on the squares" "$line" || result FAIL "on the squares" "${line:-nothing in the log}"

# With the mouse, where apps may know which keys are down.
if [ -n "${WAYLAND_DISPLAY:-}" ]; then
    result SKIP "with the mouse" "Wayland tells no app which keys are held"
else
    mouse_script="$files/mouse.js"
    cat >"$mouse_script" <<'JS'
ObjC.import("CoreGraphics");
function run(argv) {
    const known = { ctrl: [59, 0x40000], alt: [58, 0x80000], shift: [56, 0x20000] };
    const keys = argv[0].split(" ").map((name) => known[name]);
    const left = argv[1] === "Left";
    let [x, y, ...to] = argv.slice(2).map(Number);
    let flags = 0;
    const move = (x, y) => {
        const e = $.CGEventCreateMouseEvent($(), 5, { x, y }, 0);
        $.CGEventSetFlags(e, flags); $.CGEventPost(0, e); delay(0.03);
    };
    const key = (code, down) => {
        const e = $.CGEventCreateKeyboardEvent($(), code, down);
        $.CGEventSetFlags(e, flags); $.CGEventPost(0, e); delay(0.06);
    };
    move(x, y);
    for (const [code, flag] of keys) { flags |= flag; key(code, true); }
    for (; to.length > 1; [x, y, ...to] = to)
        for (let i = 1; i <= 8; i++) move(x + (to[0] - x) * i / 8, y + (to[1] - y) * i / 8);
    if (left) { key(123, true); key(123, false); }
    delay(0.6);
    for (const [code, flag] of keys.reverse()) { flags &= ~flag; key(code, false); }
}
JS
    held="ctrl alt"; other=""
    # Holds $held over the window's middle and goes to each place in turn, then presses $other.
    with_mouse() { # $1 = a picture before letting go, or "", then places in percent of the screen
        local x y w h before picture=$1 to=(); before=$(lines); shift
        read -r x y w h <<<"$(numbers)"
        x=$((x + w / 2)); y=$((y + h / 2))
        while [ $# -gt 1 ]; do to+=($((left + wide * $1 / 100)) $((top + high * $2 / 100))); shift 2; done
        if $mac; then
            [ -z "$picture" ] || { (sleep 0.9; screencapture -x "$picture") & }
            osascript -l JavaScript "$mouse_script" "$held" "$other" "$x" "$y" ${to[@]+"${to[@]}"}
        else
            local i at key
            xdotool mousemove $x $y; sleep 0.1; for key in $held; do xdotool keydown "$key"; done; sleep 0.1
            for ((at = 0; at < ${#to[@]}; at += 2)); do
                for i in 1 2 3 4 5 6 7 8; do xdotool mousemove $((x + (to[at] - x) * i / 8)) $((y + (to[at + 1] - y) * i / 8)); sleep 0.03; done
                x=${to[at]}; y=${to[at + 1]}
            done
            [ -z "$other" ] || xdotool key "$other"
            sleep 0.4
            [ -z "$picture" ] || maim "$picture"
            for key in $held; do xdotool keyup "$key"; done
        fi
        line=$(told "$before")
    }
    by_name "center third"
    with_mouse "$out/places-shadow.png" 10 50; check "mouse to the left" "0 0 50 100"
    if $mac; then
        # Its shadow is drawn over all of the display, the menu bar too, or it is too low.
        shadow=$(grep "shadow over the display" "$log" | tail -1 | sed 's/^\[[^]]*\] //')
        [[ "$shadow" == *"display: true"* ]] && result OK "its shadow" "$shadow" || result FAIL "its shadow" "${shadow:-nothing in the log}"
    fi
    with_mouse "" 90 50 50 50 12 50 50 50 90 50; check "there and back" "50 0 50 100"
    with_mouse "" 32 50; check "nearer the middle" "0 0 67 100"
    with_mouse "$out/places-shadow-corner.png" 90 90; check "to a corner" "50 50 50 50"
    # From a quarter and from a half: the middle has one size.
    with_mouse "" 50 50; middle=$(numbers); with_mouse "" 10 50; with_mouse "" 50 50
    [ -n "$middle" ] && [ "$(numbers)" = "$middle" ] && awk -v x="$left" -v w="$wide" '{ off = $1 + $3 / 2 - x - w / 2; exit !(off * off <= 100 && $3 < w * 9 / 10) }' <<<"$middle" \
        && result OK "the middle" "$middle both times" || result FAIL "the middle" "$middle, then $(numbers)"
    before=$(grep -c "with the mouse" "$log")
    with_mouse ""; [ "$(grep -c "with the mouse" "$log")" = "$before" ] && result OK "without moving" "it stays" \
        || result FAIL "without moving" "$line"
    line=$(grep "window moved" "$log" | tail -1)
    with_mouse "" 50 92; [[ "$line" == *"moved: true"* || "$line" == *"back in the layout"* ]] && result OK "the bottom puts it back" "$line" \
        || result FAIL "the bottom puts it back" "${line:-nothing in the log}"

    # Only one key, chosen while Lamhix runs.
    sed 's/^mouse_keys = .*/mouse_keys = "Shift"/' "$test_settings" >"$test_settings.new"; mv "$test_settings.new" "$test_settings"
    sleep 2; by_name "center third"; held=shift
    with_mouse "" 10 50; check "with one key" "0 0 50 100"
    before=$(grep -c "with the mouse" "$log"); was=$line
    other=Left; with_mouse "" 90 50; other=""
    [ "$(grep -c "with the mouse" "$log")" = "$before" ] && result OK "another key meanwhile" "it stays" \
        || result FAIL "another key meanwhile" "$line"
fi

by_name "toggle full screen"; first=$line
# macOS takes its time with it, on a desktop of its own.
if $mac; then sleep 2; else sleep 1; fi
if ! $mac; then if [ -n "${WAYLAND_DISPLAY:-}" ]; then grim "$out/places-full.png"; else maim "$out/places-full.png"; fi 2>/dev/null; fi
by_name "toggle full screen"
[[ "$first$line" == *"full screen or back"*"full screen or back"* ]] && result OK "full screen" "and back" || result FAIL "full screen" "$first; $line"
if $mac; then sleep 2; else sleep 1; fi

if ! $mac; then
    # KDE begins with only one.
    ! pgrep -x kwin_wayland >/dev/null || gdbus call --session --dest org.kde.KWin --object-path /VirtualDesktopManager \
        --method org.kde.KWin.VirtualDesktopManager.createDesktop 1 Two >/dev/null 2>&1
    by_name "next desktop"; first=$line
    case "$first" in
    *"1 desktops on"*)
        by_name "previous desktop"
        # GNOME takes an empty one away, and then this is the first.
        [[ "$line" == *"-1 desktops on"* || "${XDG_CURRENT_DESKTOP:-}$line" == *GNOME*"no desktop on that side"* ]] \
            && result OK "another desktop" "and back" || result FAIL "another desktop" "back: ${line:-nothing in the log}" ;;
    *"no desktop on that side"*) result OK "another desktop" "there is only one, and Lamhix says so" ;;
    *"dwm moves windows"*) result OK "another desktop" "dwm does that itself, and Lamhix says so" ;;
    *) result FAIL "another desktop" "${first:-nothing in the log}" ;;
    esac
fi

by_name "minimize window"
case "$line" in
*"window minimized"*) result OK "minimize" "$line" ;;
*"no minimized windows"*) result OK "minimize" "this desktop has none, and Lamhix says so" ;;
*) result FAIL "minimize" "${line:-nothing in the log}" ;;
esac
finish
