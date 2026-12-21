#!/usr/bin/env bash
# Checks that need key presses, on macOS and Linux: paste a snippet into a text editor,
# the action panel, a timer, pin and unpin, and adding a snippet in the settings screen.
#
# Before running: open an EMPTY text editor window (TextEdit on macOS, gedit/kate/mousepad
# on Linux) and click into it. The script gives you 5 seconds to do that, then pastes there.
# Keys are sent to whatever is in front, so keep that editor in front until it finishes.
# macOS: allow Accessibility for your terminal (System Settings > Privacy & Security).
# Linux: xdotool (X11) or wtype (Wayland).
set -uo pipefail
source "$(dirname "$0")/common.sh"
# Without Accessibility every key press fails and each check reports a confusing FAIL.
# Shift on its own changes nothing in the front app, so it is a safe probe. (An empty
# keystroke is not: it succeeds even without the permission.)
if [ "$(uname)" = Darwin ] && ! osascript -e 'tell application "System Events" to key code 56' >/dev/null 2>&1; then
    echo "Allow Accessibility for the app running this script (System Settings > Privacy &"
    echo "Security > Accessibility: Terminal, Ghostty…), then run it again."
    exit 1
fi
log="$out/lamhix-interactive.log"
start_lamhix "$log"
fails=0
result() {
    [ "$1" = FAIL ] && fails=$((fails + 1))
    printf '%-5s %-18s %s\n' "$1" "$2" "$3"
}

echo "Click into an empty text editor now; pasting in 5 seconds…"
sleep 5
"$exe" search "sig"; sleep 0.7; press Return; sleep 1
result "LOOK" "snippet paste" "the editor should now say: Best regards, / Sam"
grep -q "paste snippet:sig" "$log" && result OK "snippet paste" "Lamhix pasted (log)" \
    || result FAIL "snippet paste" "no 'paste snippet:sig' in the log"

"$exe" search "f downloads"; sleep 0.7; press ctrl+k; sleep 0.5
capture "$out/interactive-panel.png" "$log"
press Escape Escape
result "LOOK" "action panel" "interactive-panel.png: Open, Show in folder, Copy path, Pin to top"


# Pin is the third action from the end, before Set hotkey and Set short name.
app="${PIN_APP:-$( [ "$(uname)" = Darwin ] && echo Calculator || echo Files )}"
"$exe" search "$app"; sleep 0.7; press ctrl+k Up Up Up Return; "$exe" hide; sleep 0.4
"$exe" search ""; sleep 0.7; capture "$out/interactive-pinned.png" "$log"; "$exe" hide
"$exe" search "$app"; sleep 0.7; press ctrl+k Up Up Up Return; "$exe" hide
pins=$(grep -oE "launcher\] (pinned|unpinned)" "$log" | awk '{print $2}' | paste -sd, -)
[ "$pins" = "pinned,unpinned" ] && result OK "pin, unpin" "interactive-pinned.png shows $app first with a star" \
    || result FAIL "pin, unpin" "log says: $pins"
# Settings screen: Ctrl+, (Cmd+,), Snippets is three sections right, Down past "Expand in
# any app" to "Add a snippet", Enter, name, Tab, text.
"$exe" search ""; sleep 0.7; press ctrl+comma; sleep 1; press Right Right Right Down Return; sleep 0.5
type_text "tst"; press Tab; type_text "Hello from settings"; press Return; sleep 0.5
capture "$out/interactive-settings.png" "$log"
press Escape; "$exe" hide
grep -q '^tst = "Hello from settings"' "$test_settings" \
    && result OK "settings screen" "a snippet added there is in settings.toml" \
    || result FAIL "settings screen" "no tst snippet in $test_settings"
# A script command that shows its output: Enter on "greet Sam" runs the test script.
"$exe" search "greet Sam"; sleep 0.7; press Return; sleep 3
capture "$out/interactive-script.png" "$log"
press Escape; "$exe" hide
grep -q "script output: Hello, Sam!" "$log" \
    && result OK "script command" "interactive-script.png shows Hello, Sam! and مرحبا" \
    || result FAIL "script command" "no 'script output: Hello, Sam!' in the log"
# The timer last, so its notification is never on screen during the other checks.
"$exe" search "timer 3s"; sleep 0.7; press Return; sleep 5
grep -qE "timer [0-9]+ done" "$log" && result OK "timer" "a notification should have appeared" \
    || result FAIL "timer" "no 'timer done' in the log"
pkill -f -- "$exe --hidden" 2>/dev/null || true
[ "$fails" -eq 0 ]
