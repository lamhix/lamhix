#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
if $mac && ! osascript -e 'tell application "System Events" to key code 56' >/dev/null 2>&1; then
    echo "Allow Accessibility for the app running this script (System Settings > Privacy &"
    echo "Security > Accessibility: Terminal, Ghostty…), then run it again."
    exit 1
fi
begin keys

if ! $wayland; then
    other=; stays=
    if ! $mac && command -v mousepad >/dev/null; then
        "$exe" hide; mousepad --disable-server >/dev/null 2>&1 & other=$!; sleep 3
    fi
    for _ in 1 2; do
        "$exe" show; sleep 1; [ "$(shown)" = true ] || stays="$stays not-open"
        beside "$log"; [ "$(shown)" = false ] || stays="$stays open"
    done
    [ -z "$stays" ] && result OK "a click beside it" "hides it, also the second time" || result FAIL "a click beside it" "after it:$stays"
    "$exe" hide
    if [ -n "$other" ]; then
        kill "$other" 2>/dev/null; without=0; sleep 0.5
        for _ in 1 2 3; do
            "$exe" show; sleep 0.8; "$exe" hide; sleep 0.3
            mousepad --disable-server >/dev/null 2>&1 & other=$!; sleep 2
            xdotool getwindowfocus getwindowname 2>/dev/null | grep -qi mousepad || without=$((without + 1))
            kill "$other"; wait "$other" 2>/dev/null; sleep 0.3
        done
        [ $without = 0 ] && result OK "an app after it" "has the keyboard, three times" || result FAIL "an app after it" "$without of 3 times without the keyboard"
    fi
fi

paste="$out/paste-here.txt"; echo "Click below this line." >"$paste"
edit_text "$paste"
echo "Click into the text file that opened, below its line; pasting in 8 seconds…"
sleep 8
open_with "sig"; press Return; sleep 1.5
if [ -n "${ANSWER_GNOME:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" = GNOME ]; then
    capture "$out/keys-question.png" "$log"
    press Tab; type_text " "; press Tab Tab Return; sleep 2
fi
in_editor s; sleep 0.5
if grep -q "Best regards" "$paste"; then result OK "snippet arrived" "the text file says: Best regards, / Sam"
elif grep -q "this desktop would ask each time" "$log"; then
    result SKIP "snippet arrived" "this GNOME can't remember the answer to its question; Lamhix copies instead"
elif [ -n "${ANSWER_GNOME:-}" ]; then
    result FAIL "snippet arrived" "the text file says: $(head -c 80 "$paste" | tr '\n' '/'); $(last "could not paste")"
else
    result LOOK "snippet arrived" "the editor should now say: Best regards, / Sam (the file was not saved)"
fi
grep -q "paste snippet:sig" "$log" && result OK "snippet paste" "Lamhix pasted (log)" \
    || result FAIL "snippet paste" "no 'paste snippet:sig' in the log"
close_text paste-here.txt

terminal=
$mac || for name in $($wayland && echo foot || echo st stterm); do
    ! command -v "$name" >/dev/null || terminal=$name
done
if [ -n "$terminal" ]; then
    typed="$out/pasted-in-terminal.txt"; : >"$typed"
    if [ "$terminal" = foot ]; then foot sh -c "cat >'$typed'" 2>/dev/null & else "$terminal" -e sh -c "cat >'$typed'" 2>/dev/null & fi
    window=$!; sleep 2
    "$exe" search "sig"; sleep 1; press Return; sleep 1.5
    capture "$out/keys-terminal.png" "$log"
    kill $window 2>/dev/null
    if grep -q "Best regards" "$typed"; then result OK "paste in a terminal" "$terminal got the snippet"
    elif grep -q "this desktop would ask each time" "$log"; then
        result SKIP "paste in a terminal" "this GNOME can't remember the answer to its question; Lamhix copies instead"
    else result FAIL "paste in a terminal" "$terminal got '$(head -c 80 "$typed")'; $(last "pasting with|could not paste")"; fi
fi

open_with "f downloads"; press ctrl+k; sleep 0.5
capture "$out/keys-panel.png" "$log"; press Escape Escape
result LOOK "action panel" "keys-panel.png: Open, Show in folder, Copy path, Pin to top"

for key in Tab Right; do
    [ $key = Tab ] && typed="lock scr" || typed="sle"
    [ $key = Tab ] && whole="lock screen" || whole="sleep"
    open_with "$typed"; capture "$out/keys-completion-$key.png" "$log"; press $key
    if wait_for_results "$whole" 5; then result OK "completion, $key" "\"$typed\" became \"$whole\""
    else result FAIL "completion, $key" "no search for '$whole' in the log"; fi
done

open_with ""; app="${PIN_APP:-$($mac && echo Calculator || rows "" | sed 's/ | .*//')}"
open_with "$app"; press ctrl+k Up Up Up Return; sleep 0.3
open_with ""; capture "$out/keys-pinned.png" "$log"
open_with "$app"; press ctrl+k Up Up Up Return; sleep 0.3; "$exe" hide
pins=$(grep -oE "\] (pinned|unpinned) " "$log" | awk '{print $2}' | paste -sd, -)
[ "$pins" = "pinned,unpinned" ] && result OK "pin, unpin" "keys-pinned.png shows $app first with a star" \
    || result FAIL "pin, unpin" "log says: $pins"

open_with "greet Sam"; press Return
wait_log "$log" "script output: Hello, Sam!" 6 && result OK "script command" "keys-script.png shows Hello, Sam! and مرحبا" \
    || result FAIL "script command" "no 'script output: Hello, Sam!' in the log"
sleep 0.4; capture "$out/keys-script.png" "$log"; press Escape
sed 's/Test Greeting/Late Arrival/' "$root/scripts/test/scripts/greet.sh" >"$root/target/scripts/late.sh"; chmod +x "$root/target/scripts/late.sh"
open_with "late arrival"
[[ "$(rows "late arrival")" == "Late Arrival"* ]] && result OK "a new script" "found without starting Lamhix again" \
    || result FAIL "a new script" "a script added while Lamhix runs is not found"
rm -f "$root/target/scripts/late.sh"

open_with "timer 3s"; press Return
wait_log "$log" "timer [0-9]+ done" 8 && result OK "timer" "a notification should have appeared" \
    || result FAIL "timer" "no 'timer done' in the log"

if command -v python3 >/dev/null; then
    port=18765
    python3 -c "import socket, time; s = socket.create_server(('127.0.0.1', $port)); time.sleep(120)" & server=$!; disown
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        python3 -c "import socket; socket.create_connection(('127.0.0.1', $port), 1)" 2>/dev/null && break
        sleep 0.5
    done
    open_with "port $port"; sleep 0.5; capture "$out/keys-port.png" "$log"
    press Return; sleep 0.4; kill -0 $server 2>/dev/null; asked=$?
    press Return; sleep 1.5
    if [ $asked = 0 ] && ! kill -0 $server 2>/dev/null; then result OK "end a program" "port $port, after a second Enter"; else
        result FAIL "end a program" "it lists: $(rows "port $port")"; kill $server 2>/dev/null
    fi
    wait $server 2>/dev/null
fi
finish
