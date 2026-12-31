#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
if $mac; then result SKIP "windows" "by hand on a Mac: run-by-hand.sh"; exit 0; fi
command -v mousepad >/dev/null || { result SKIP "windows" "Mousepad isn't installed"; exit 0; }
! pgrep -x mousepad >/dev/null || { result SKIP "windows" "Mousepad is open"; exit 0; }
begin windows
files="$out/windows"; rm -rf "$files"; mkdir -p "$files"
echo one >"$files/alpha.txt"; echo two >"$files/beta.txt"
if $wayland && ! command -v slurp >/dev/null; then
    mkdir -p "$out/bin"
    printf '#!/bin/sh\necho "0,0 1600x1000"\n' >"$out/bin/slurp"; chmod +x "$out/bin/slurp"
fi
editors() { mousepad --opening-mode=window "$files/alpha.txt" "$files/beta.txt" >/dev/null 2>&1 & sleep 3; }
finish_windows() { pkill -x mousepad; finish; }
editors

open_with "w "; capture "$out/windows-list.png" "$log"
got=$(rows "w ")
if [[ "$got" == *"see your windows"* ]]; then
    result SKIP "windows" "$got"; finish_windows
fi
[[ "$got" == *alpha.txt* && "$got" == *beta.txt* ]] && result OK "open windows" "$got" \
    || { result FAIL "open windows" "it lists: $got; $(grep "could not" "$log" | tail -1)"; finish_windows; }

for name in alpha beta; do
    other=$([ $name = alpha ] && echo beta || echo alpha)
    open_with "w $name"; press Return; sleep 0.8
    open_with "w "; got=$(rows "w ")
    [[ "$got" == *$name.txt*"|"*$other.txt* ]] && result OK "switch to $name" "it is in front" \
        || result FAIL "switch to $name" "in front is: $got"
done
"$exe" hide; sleep 0.5

if $wayland; then
    result SKIP "snippets as you type" "Wayland tells no app what is typed in others"
else
    typed() {
        type_text "$2"; sleep 1.5; xdotool key ctrl+s; sleep 0.8
        grep -qF -- "$4" "$3" && ! grep -qF ";" "$3" && result OK "$1" "$(head -3 "$3" | tr '\n' '|')" \
            || result FAIL "$1" "the file has: $(tr '\n' '|' <"$3"); $(grep snippet "$log" | tail -1)"
    }
    open_with "w alpha"; press Return; sleep 1
    typed "snippets as you type" "x ;sig" "$files/alpha.txt" "Best regards,"
    [ "$(sed -n 2p "$files/alpha.txt" | cut -c1-3)" = Sam ] && result OK "its second line" "Sam" || result FAIL "its second line" "$(sed -n 2p "$files/alpha.txt")"
fi

if ! command -v tesseract >/dev/null; then
    result SKIP "text from the screen" "Tesseract isn't installed"
elif $wayland && { [ ! -x "$out/bin/slurp" ] || [[ "${XDG_CURRENT_DESKTOP:-}" == *GNOME* || "${XDG_CURRENT_DESKTOP:-}" == *KDE* ]]; }; then
    result SKIP "text from the screen" "the desktop picks the part, by hand"
else
    copy "nothing yet"
    printf '\n  Reading the screen works\n' >"$files/gamma.txt"; mousepad --opening-mode=window "$files/gamma.txt" >/dev/null 2>&1 & sleep 2
    open_with "copy text from screen"; press Return; sleep 1
    if ! $wayland; then
        read -r width height <<<"$(xdotool getdisplaygeometry)"
        xdotool mousemove 0 0 mousedown 1; sleep 0.2; xdotool mousemove $((width / 2)) $((height / 2)); sleep 0.2
        maim "$out/windows-drag.png"; xdotool mousemove $((width - 1)) $((height - 1)) mouseup 1
    fi
    sleep 5
    [[ "$(clipboard)" == *"Reading the screen works"* ]] && result OK "text from the screen" "$(grep -o "read at .*" "$log" | tail -1)" \
        || result FAIL "text from the screen" "$(grep -iE "screen|tesseract|read at" "$log" | tail -1); the clipboard has: $(clipboard | head -12 | tr '\n' '|')"
    open_with "w gamma"; press ctrl+k Down Return; sleep 1.5
fi

open_with "w beta"; press ctrl+k Down Return; sleep 1.5
open_with "w "; got=$(rows "w ")
[[ "$got" == *alpha.txt* && "$got" != *beta.txt* ]] && result OK "close a window" "$got" || result FAIL "close a window" "it lists: $got"

open_with "ws probe"; press Return; sleep 1
saved=$(sed -n '/workspaces/,$p' "$test_settings" | grep -o "app = \"[^\"]*\"" | wc -l)
[ "$saved" -ge 1 ] && result OK "save a workspace" "with $saved windows" \
    || result FAIL "save a workspace" "no workspace in $test_settings"
"$exe" hide; pkill -x mousepad; sleep 1.5
open_with "ws probe"; press Return; sleep 9
line=$(grep "workspace probe is open" "$log" | tail -1)
[[ "$line" =~ ([0-9]+)" of "([0-9]+)" windows" && "${BASH_REMATCH[1]}" = "${BASH_REMATCH[2]}" ]] \
    && result OK "bring it back" "${line##*INFO }" || result FAIL "bring it back" "${line:-$(grep workspace "$log" | tail -1)}"

if [[ "$(pgrep -cx mousepad)" -gt 0 ]]; then
    open_with "mousepad"; press ctrl+k Down Return; sleep 6
    pgrep -x mousepad >/dev/null && result FAIL "quit an app" "$(grep -i "quit" "$log" | tail -1)" \
        || result OK "quit an app" "all its windows closed"
fi
finish_windows
