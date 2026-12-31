#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
command -v python3 >/dev/null || { result SKIP "say what to do" "python3 isn't installed"; exit 0; }
begin do
made_up_ai

shows() { [[ "$(rows "$2")" == "$3"* ]] && result OK "$1" "$(rows "$2")" || result FAIL "$1" "$(rows "$2")"; }
has() { grep -qF -- "$1" "$test_settings"; }
is() { has "$2" && result OK "$1" "$2" || result FAIL "$1" "no $2"; }
isnt() { has "$2" && result FAIL "$1" "there is $2" || result OK "$1" "no $2"; }
work_out() { open_with "$1"; press Return; sleep 1.5; }

typed="do dark theme"
open_with "$typed"
[[ "$(rows "$typed")" != *"Do: "* ]] && result OK "without an AI" "it isn't offered" || result FAIL "without an AI" "$(rows "$typed")"
set_setting 'ai = "ollama"'; set_setting 'theme = "light"'
open_with "do "; capture "$out/do-page.png" "$log"
shows "the page" "do " "Turn the volume down"

open_with "$typed"; shows "with an AI" "$typed" "Do: dark theme"
press Return; sleep 1.5; capture "$out/do-one.png" "$log"
shows "what will change" "$typed" "Theme: Light → Dark"
is "not before you say so" 'theme = "light"'
press Return; sleep 0.8; capture "$out/do-done.png" "$log"
is "change it" 'theme = "dark"'
press ctrl+z; sleep 0.8
is "take it back" 'theme = "light"'

typed="do dark theme, blue and no clipboard, thanks"
work_out "$typed"; capture "$out/do-several.png" "$log"
shows "several" "$typed" "Do these 3 steps"
press Return; sleep 0.8
is "all of them" 'theme = "dark"'; is "and the colour" 'accent = "blue"'; is "and the clipboard" 'clipboard_history = false'
press ctrl+z; sleep 0.8
is "back at once" 'theme = "light"'; isnt "with the rest" 'clipboard_history = false'
work_out "$typed"; press Down Return; sleep 0.8
is "one of them" 'theme = "dark"'; isnt "and no other" 'accent = "blue"'
press ctrl+z; sleep 0.8

typed="do blue and show the clipboard"
work_out "$typed"; shows "a page comes last" "$typed" "Do these 2 steps | Accent colour: "
press Return; sleep 1.5; capture "$out/do-page-last.png" "$log"
is "the setting" 'accent = "blue"'
grep -qF 'results for "clip "' "$log" && result OK "and the page" "" || result FAIL "and the page" "$(tail -1 "$log")"

typed="do clipboard with ctrl shift y"
work_out "$typed"; shows "a hotkey" "$typed" "Hotkey of Clipboard History: "
press Return; sleep 0.8; is "give it" '"mode:clipboard" = "Ctrl+Shift+Y"'
typed="do lock with ctrl shift y"
work_out "$typed"; capture "$out/do-taken.png" "$log"; press Return; sleep 0.8
is "take the keys" '= "Ctrl+Shift+Y"'; isnt "from the other" '"mode:clipboard" = "Ctrl+Shift+Y"'
press ctrl+z; sleep 0.8; is "give them back" '"mode:clipboard" = "Ctrl+Shift+Y"'

typed="do shut down"
work_out "$typed"; press Return; sleep 0.8; capture "$out/do-care.png" "$log"
grep -qF "step: Shut Down" "$log" && result FAIL "shutting down" "it didn't ask" || result OK "shutting down" "one Enter isn't enough"

typed="do something else"
work_out "$typed"; capture "$out/do-asks.png" "$log"; shows "it asks" "do " "What should I do?"
type_text "dark theme"; sleep 0.8; shows "an answer" "do dark theme" "Answer: dark theme"
press Return; sleep 1.5; capture "$out/do-answered.png" "$log"
last_asked | grep -q "something else.*What should I do?.*dark theme" && result OK "with the question" "the first words and the question go along" \
    || result FAIL "with the question" "$(last_asked | tail -c 200)"
press Return; sleep 0.8; is "and it is done" 'theme = "dark"'; press ctrl+z; sleep 0.8
typed="do wait for the tea"
work_out "$typed"; shows "a timer" "$typed" "Start a 20:00 timer"; press Return; sleep 0.8
open_with "timer"; shows "it runs" "timer" "19:"
typed="do which timers"
work_out "$typed"; shows "all timers" "$typed" "Open Timers"
typed="do half as loud"
work_out "$typed"; shows "a level of sound" "$typed" "Volume: 50%"
typed="use the dark theme"
open_with "$typed"
[[ "$(rows "$typed")" != *"Do: "* ]] && result OK "without the word" "it isn't offered" || result FAIL "without the word" "$(rows "$typed")"
set_setting 'do_without_word = true'
open_with "$typed"; capture "$out/do-without-word.png" "$log"; shows "when chosen" "$typed" "Do: use the dark theme"
press Return; sleep 1.5; shows "its step" "$typed" "Theme: "
press Return; sleep 0.8; is "and it changes" 'theme = "dark"'; press ctrl+z; sleep 0.8
open_with "best coffee in amman"
[[ "$(rows "best coffee in amman")" == *" | Do: best coffee"* ]] && result OK "no request" "the web search is first" || result FAIL "no request" "$(rows "best coffee in amman")"
set_setting 'do_without_word = false'
typed="do pink"
work_out "$typed"; shows "what can't be" "$typed" "Accent colour can't be “pink”."
before=$(wc -l <"$asked")
typed="do the key is sk-0123456789abcdefghijkl"
work_out "$typed"; capture "$out/do-key.png" "$log"
[ "$(wc -l <"$asked")" = "$before" ] && ! grep -q "sk-0123" "$asked" && result OK "keys stay here" "$(rows "$typed")" || result FAIL "keys stay here" "it was sent"

set_setting 'ai_do = "ollama pretend:2b"'
work_out "do blue, please"
last_asked | grep -q '"model": "pretend:2b"' && result OK "its own model" "pretend:2b" || result FAIL "its own model" "$(last_asked | cut -c1-60)"

app=Mousepad; ! $mac || app=TextEdit
if $wayland || { [ "$app" = Mousepad ] && ! command -v mousepad >/dev/null; } || pgrep -x "$app|mousepad" >/dev/null; then
    result SKIP "open at a place" "it needs X11, and $app closed"
else
    typed="do open $app left"
    work_out "$typed"; shows "open at a place" "$typed" "Open $app: Left Half"
    press Return
    for _ in $(seq 40); do grep -q "workspace $app is open" "$log" && break; sleep 0.5; done
    grep -q "workspace $app is open .* 1 of 1 windows" "$log" && result OK "it is there" "" || result FAIL "it is there" "$(last "workspace $app")"
    if [ "$app" = Mousepad ]; then pkill -x mousepad; else osascript -e 'quit app "TextEdit"'; fi
fi

no_made_up_ai
finish
