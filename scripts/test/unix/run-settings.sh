#!/usr/bin/env bash
# Checks settings changed in one's own words on Linux and macOS: what a made-up AI
# (scripts/test/ai.py) works out is shown first, then changed, and taken back. About a minute.
#
# Leave the keyboard and the mouse alone while it runs. It needs the tools of
# run-interactive.sh, and python3.
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
log="$out/lamhix-settings.log"; asked="$out/settings-asked.jsonl"; : >"$asked"; port=18768
python3 "$root/scripts/test/ai.py" serve $port "$asked" & server=$!
export OLLAMA_HOST="127.0.0.1:$port"
start_lamhix "$log"

open_with() { "$exe" hide; sleep 0.3; "$exe" search "$1"; sleep 0.8; }
rows() { grep -F "results for \"$1\": " "$log" | tail -1 | sed 's/.*": //'; }
shows() { # $1 = name, $2 = what is typed, $3 = how the rows begin
    [[ "$(rows "$2")" == "$3"* ]] && result OK "$1" "$(rows "$2")" || result FAIL "$1" "$(rows "$2")"
}
has() { grep -qF -- "$1" "$test_settings"; }
is() { # $1 = name, $2 = a line that settings.toml is to have
    has "$2" && result OK "$1" "$2" || result FAIL "$1" "no $2"
}
isnt() { has "$2" && result FAIL "$1" "there is $2" || result OK "$1" "no $2"; }
work_out() { open_with "$1"; press Return; sleep 1.5; }

open_with "settings dark theme"
[[ "$(rows "settings dark theme")" != *"Change: "* ]] && result OK "without an AI" "it isn't offered" || result FAIL "without an AI" "$(rows "settings dark theme")"
"$exe" hide; { echo 'ai = "ollama"'; echo 'theme = "light"'; grep -v '^theme' "$test_settings"; } >"$test_settings.new"; mv "$test_settings.new" "$test_settings"; sleep 1
open_with "settings "; capture "$out/settings-page.png" "$log"
shows "the page" "settings " "Lamhix Settings"

typed="settings dark theme"
open_with "$typed"; shows "with an AI" "$typed" "Change: dark theme"
press Return; sleep 1.5; capture "$out/settings-one.png" "$log"
shows "what will change" "$typed" "Theme: Light → Dark"
is "not before you say so" 'theme = "light"'
press Return; sleep 0.8; capture "$out/settings-done.png" "$log"
is "change it" 'theme = "dark"'
press ctrl+z; sleep 0.8
is "take it back" 'theme = "light"'

typed="settings dark theme, blue and no clipboard, thanks"
work_out "$typed"; capture "$out/settings-several.png" "$log"
shows "several" "$typed" "Make these 3 changes"
press Return; sleep 0.8
is "all of them" 'theme = "dark"'; is "and the colour" 'accent = "blue"'; is "and the clipboard" 'clipboard_history = false'
press ctrl+z; sleep 0.8
is "back at once" 'theme = "light"'; isnt "with the rest" 'clipboard_history = false'
work_out "$typed"; press Down Return; sleep 0.8
is "one of them" 'theme = "dark"'; isnt "and no other" 'accent = "blue"'

typed="settings clipboard with ctrl shift y"
work_out "$typed"; shows "a hotkey" "$typed" "Hotkey of Clipboard History: "
press Return; sleep 0.8; is "give it" '"mode:clipboard" = "Ctrl+Shift+Y"'
"$exe" hide; sleep 0.5; press ctrl+shift+y; sleep 0.8
grep -F 'results for "clip "' "$log" >/dev/null && result OK "it opens" "" || result FAIL "it opens" "$(tail -1 "$log")"
typed="settings lock with ctrl shift y"
work_out "$typed"; capture "$out/settings-taken.png" "$log"; press Return; sleep 0.8
is "take the keys" '= "Ctrl+Shift+Y"'; isnt "from the other" '"mode:clipboard" = "Ctrl+Shift+Y"'
press ctrl+z; sleep 0.8; is "give them back" '"mode:clipboard" = "Ctrl+Shift+Y"'

typed="settings something else"
work_out "$typed"; shows "not understood" "$typed" "What should change?"
typed="settings pink"
work_out "$typed"; shows "what can't be" "$typed" "Accent colour can't be “pink”."
before=$(wc -l <"$asked")
typed="settings the key is sk-0123456789abcdefghijkl"
work_out "$typed"; capture "$out/settings-key.png" "$log"
[ "$(wc -l <"$asked")" = "$before" ] && ! grep -q "sk-0123" "$asked" && result OK "keys stay here" "$(rows "$typed")" || result FAIL "keys stay here" "it was sent"

"$exe" hide; pkill -f -- "$exe --hidden"; kill $server 2>/dev/null
[ $fails = 0 ]
