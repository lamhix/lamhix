#!/usr/bin/env bash
# Checks that need key presses, on macOS and Linux: paste a snippet into a text editor,
# the action panel, a timer, pin and unpin, and adding a snippet in the settings screen.
#
# It opens a text file in your text editor. Click into it: 8 seconds later it pastes
# there.
# Keys are sent to whatever is in front, so keep that editor in front until it finishes.
# macOS: allow Accessibility for your terminal (System Settings > Privacy & Security).
# Linux: xdotool (X11) or wtype (Wayland). GNOME asks once whether Lamhix may press keys:
# turn on Allow Remote Interaction, then Share.
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
# Without Accessibility every key press fails and each check reports a confusing FAIL.
# Shift on its own changes nothing in the front app, so it is a safe probe. (An empty
# keystroke is not: it succeeds even without the permission.)
if [ "$(uname)" = Darwin ] && ! osascript -e 'tell application "System Events" to key code 56' >/dev/null 2>&1; then
    echo "Allow Accessibility for the app running this script (System Settings > Privacy &"
    echo "Security > Accessibility: Terminal, Ghostty…), then run it again."
    exit 1
fi
log="$out/lamhix-interactive.log"
# Pins and rankings of an earlier run would move the actions of the panel.
rm -f "$data/lamhix-test/frecency.json"
start_lamhix "$log"
# Not empty: Linux has no app to open an empty file with.
paste="$out/paste-here.txt"; echo "Click below this line." >"$paste"
if [ "$(uname)" = Darwin ]; then open -e "$paste"; else "${TEXT_EDITOR:-xdg-open}" "$paste" >/dev/null 2>&1 & fi
echo "Click into the text file that opened, below its line; pasting in 8 seconds…"
sleep 8
"$exe" search "sig"
# The first time it opens takes longest: wait until it is drawn, or Enter comes too early.
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    grep -q "first frame" "$log" && break
    sleep 0.25
done
sleep 0.7; press Return; sleep 1.5
if [ -n "${ANSWER_GNOME:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" = GNOME ]; then
    capture "$out/interactive-question.png" "$log"
    press Tab; type_text " "; press Tab Tab Return; sleep 2
fi
# Save it, to see what arrived.
if [ "$(uname)" = Darwin ]; then
    osascript -e 'tell application "System Events" to keystroke "s" using command down' >/dev/null 2>&1
elif [ -n "${WAYLAND_DISPLAY:-}" ]; then wtype -M ctrl s -m ctrl; else xdotool key ctrl+s; fi
sleep 1
if grep -q "Best regards" "$paste"; then result OK "snippet arrived" "the text file says: Best regards, / Sam"
elif grep -q "this desktop would ask each time" "$log"; then
    result SKIP "snippet arrived" "this GNOME can't remember the answer to its question; Lamhix copies instead"
elif [ -n "${ANSWER_GNOME:-}" ]; then
    result FAIL "snippet arrived" "the text file says: $(head -c 80 "$paste" | tr '\n' '/'); $(grep "could not paste" "$log" | tail -1)"
else
    result LOOK "snippet arrived" "the editor should now say: Best regards, / Sam (the file was not saved)"
fi
grep -q "paste snippet:sig" "$log" && result OK "snippet paste" "Lamhix pasted (log)" \
    || result FAIL "snippet paste" "no 'paste snippet:sig' in the log"

# Terminals paste with other keys. This one writes down each line that arrives.
terminal=
[ "$(uname)" = Darwin ] || for name in $([ -n "${WAYLAND_DISPLAY:-}" ] && echo foot || echo st stterm); do
    ! command -v "$name" >/dev/null || terminal=$name
done
if [ -n "$terminal" ]; then
    typed="$out/pasted-in-terminal.txt"; : >"$typed"
    if [ "$terminal" = foot ]; then foot sh -c "cat >'$typed'" 2>/dev/null & else "$terminal" -e sh -c "cat >'$typed'" 2>/dev/null & fi
    window=$!; sleep 2
    "$exe" search "sig"; sleep 1; press Return; sleep 1.5
    capture "$out/interactive-terminal.png" "$log"
    kill $window 2>/dev/null
    if grep -q "Best regards" "$typed"; then result OK "paste in a terminal" "$terminal got the snippet"
    elif grep -q "this desktop would ask each time" "$log"; then
        result SKIP "paste in a terminal" "this GNOME can't remember the answer to its question; Lamhix copies instead"
    else result FAIL "paste in a terminal" "$terminal got '$(head -c 80 "$typed")'; $(grep "pasting with\|could not paste" "$log" | tail -1)"; fi
fi

"$exe" search "f downloads"; sleep 0.7; press ctrl+k; sleep 0.5
capture "$out/interactive-panel.png" "$log"
press Escape Escape
result "LOOK" "action panel" "interactive-panel.png: Open, Show in folder, Copy path, Pin to top"


# The rest of a name is offered after what is typed: Tab takes it, and so does Right.
for key in Tab Right; do
    [ $key = Tab ] && typed="lock scr" || typed="sle"
    [ $key = Tab ] && whole="lock screen" || whole="sleep"
    "$exe" search "$typed"; wait_for_results "$log" "$typed" 5; sleep 0.4
    capture "$out/interactive-completion-$key.png" "$log"
    press $key
    if wait_for_results "$log" "$whole" 5; then result OK "completion, $key" "\"$typed\" became \"$whole\""
    else result FAIL "completion, $key" "no search for '$whole' in the log"; fi
    "$exe" hide; sleep 0.3
done

# Pin is the third action from the end, before Set hotkey and Set short name.
# On Linux it is the first app Lamhix found: there is none that every desktop has.
first_app() { grep -F 'results for "": ' "$log" | head -1 | sed 's/.*results for "": //; s/ | .*//'; }
app="${PIN_APP:-$( [ "$(uname)" = Darwin ] && echo Calculator || first_app )}"
"$exe" search "$app"; sleep 0.7; press ctrl+k Up Up Up Return; "$exe" hide; sleep 0.4
"$exe" search ""; sleep 0.7; capture "$out/interactive-pinned.png" "$log"; "$exe" hide
"$exe" search "$app"; sleep 0.7; press ctrl+k Up Up Up Return; "$exe" hide
pins=$(grep -oE "\] (pinned|unpinned) " "$log" | awk '{print $2}' | paste -sd, -)
[ "$pins" = "pinned,unpinned" ] && result OK "pin, unpin" "interactive-pinned.png shows $app first with a star" \
    || result FAIL "pin, unpin" "log says: $pins"
# Settings screen: Ctrl+, (Cmd+,), Snippets is four sections right, Down past "Expand in
# any app" to "Add a snippet", Enter, name, Tab, text.
"$exe" search ""; sleep 0.7; press ctrl+comma; sleep 1; press Right Right Right Right Down Return; sleep 0.5
type_text "tst"; press Tab; type_text "Hello from settings"; press Return; sleep 0.5
capture "$out/interactive-settings.png" "$log"
press Escape; "$exe" hide
grep -q '^tst = "Hello from settings"' "$test_settings" \
    && result OK "settings screen" "a snippet added there is in settings.toml" \
    || result FAIL "settings screen" "no tst snippet in $test_settings"
# Finding a setting: two words that are only other names for the theme, Enter goes to it, and
# Enter, Down and Enter there choose the dark one. Nothing is pressed if it isn't found.
"$exe" search ""; sleep 0.7; press ctrl+comma; sleep 1; type_text "night mode"; sleep 0.5
capture "$out/interactive-find-setting.png" "$log"
press Return; sleep 0.5
if grep -q 'found "Theme" in General' "$log"; then
    press Return; sleep 0.3; press Down Return; sleep 0.5
    grep -q '^theme = "dark"' "$test_settings" \
        && result OK "find a setting" "\"night mode\" went to the theme, and Enter changed it" \
        || result FAIL "find a setting" "the theme wasn't changed there"
else result FAIL "find a setting" "$(grep 'settings found' "$log" | tail -1)"; fi
"$exe" hide; sleep 0.4
# Its place on the screen, the seventh option: up to the top with the arrow keys, there the
# next time too, and Backspace takes it to the usual one. Wayland tells no app where its
# window is: there the picture shows it.
top() { grep -o "window at [^ ]* [^ ]*" "$log" | tail -1 | awk '{print int($4)}'; }
open_place() { "$exe" search ""; sleep 0.7; press ctrl+comma; sleep 1; press Down Down Down Down Down Down; sleep 0.3; }
if [ -n "${WAYLAND_DISPLAY:-}" ] && [[ "${XDG_CURRENT_DESKTOP:-}" == *GNOME* ]]; then
    result SKIP "place" "this desktop places every window itself"
else
    open_place; usual=$(top)
    press Return; for _ in $(seq 21); do press Up; done; sleep 0.4; press Return; sleep 0.6; "$exe" hide
    "$exe" search ""; sleep 1; capture "$out/interactive-place.png" "$log"; at=$(top); "$exe" hide
    if grep -q '^open_at = 100' "$test_settings" && { [ -n "${WAYLAND_DISPLAY:-}" ] || [ "$at" -lt "$usual" ]; }; then
        result OK "place, at the top" "from $usual to $at"
    else result FAIL "place, at the top" "from $usual to $at; $(grep open_at "$test_settings")"; fi
    open_place; press BackSpace; sleep 0.6; "$exe" hide
    "$exe" search ""; sleep 1; at=$(top); "$exe" hide
    if ! grep -q '^open_at' "$test_settings" && [ "$at" = "$usual" ]; then result OK "place, the usual" "back to $at"
    else result FAIL "place, the usual" "at $at, not $usual; $(grep open_at "$test_settings")"; fi
fi
# A script command that shows its output: Enter on "greet Sam" runs the test script.
"$exe" search "greet Sam"; sleep 0.7; press Return; sleep 3
capture "$out/interactive-script.png" "$log"
press Escape; "$exe" hide
grep -q "script output: Hello, Sam!" "$log" \
    && result OK "script command" "interactive-script.png shows Hello, Sam! and مرحبا" \
    || result FAIL "script command" "no 'script output: Hello, Sam!' in the log"
# A script put in the folder while Lamhix runs is there the next time it opens.
sed 's/Test Greeting/Late Arrival/' "$root/scripts/test/scripts/greet.sh" >"$root/target/scripts/late.sh"; chmod +x "$root/target/scripts/late.sh"
"$exe" search "late arrival"
if wait_for_results "$log" "late arrival" 5 && grep -qF 'results for "late arrival": Late Arrival' "$log"; then
    result OK "a new script" "found without starting Lamhix again"
else
    result FAIL "a new script" "a script added while Lamhix runs is not found"
fi
"$exe" hide; rm -f "$root/target/scripts/late.sh"
# The store: Enter installs Notes, a note is written, and the panel removes it again.
notes="$root/target/extensions/notes"
"$exe" search "store notes"; sleep 0.7; press Return; sleep 1
[ -f "$notes/icon.svg" ] && result OK "store, install" "Notes is in the extensions folder" \
    || result FAIL "store, install" "no $notes/icon.svg"
"$exe" search "note from the test"; wait_for_results "$log" "note from the test" 5; press Return; sleep 1
capture "$out/interactive-note.png" "$log"; "$exe" hide
grep -q "from the test" "$notes/storage.json" 2>/dev/null && result OK "store, use" "a note was written down" \
    || result FAIL "store, use" "the note is not in $notes/storage.json"
"$exe" search "store notes"; sleep 0.7; press ctrl+k Down Return; sleep 1; "$exe" hide
if [ ! -f "$notes/extension.toml" ] && [ -f "$notes/storage.json" ]; then
    result OK "store, remove" "it is gone and what it saved stayed"
else
    result FAIL "store, remove" "see what is left in $notes"
fi
# A link of the store's website only searches.
"$exe" "lamhix://store/weather"
if wait_for_results "$log" "store weather" 5 && [ ! -d "$root/target/extensions/weather" ]; then
    result OK "store, link" "it shows Weather and installs nothing"
else
    result FAIL "store, link" "no search for 'store weather' in the log, or it was installed"
fi
"$exe" hide
# The timer last, so its notification is never on screen during the other checks.
"$exe" search "timer 3s"; sleep 0.7; press Return; sleep 5
grep -qE "timer [0-9]+ done" "$log" && result OK "timer" "a notification should have appeared" \
    || result FAIL "timer" "no 'timer done' in the log"
pkill -f -- "$exe --hidden" 2>/dev/null || true
[ "$fails" -eq 0 ]
