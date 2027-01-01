#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
command -v python3 >/dev/null || { result SKIP "ask the AI" "python3 isn't installed"; exit 0; }
begin ai
copied_before=$(clipboard)
made_up_ai; chats="$kept/chats.json"
answers_with() { set_setting "ai = \"$1\""; }
opened() { count "conversation opened"; }

open_with "why is the sky blue"; "$exe" hide
! grep -F 'results for "why is the sky blue"' "$log" | grep -q "Ollama" && result OK "off at first" "nobody is offered until one is chosen" \
    || result FAIL "off at first" "$(grep -F 'results for "why is the sky blue"' "$log" | tail -1)"
open_with "ai on selected text"; press Return; sleep 1.5; "$exe" hide
grep -q "settings opened" "$log" && result OK "choose one first" "its settings open" || result FAIL "choose one first" "$(tail -1 "$log")"

printf '[hotkeys]\n"cmd:aitext" = "Ctrl+Alt+Shift+F10"\n' >>"$test_settings"
answers_with ollama
open_with "شه"; capture "$out/ai-other-layout.png" "$log"; got=$(rows "شه")
case "$got" in
    *"Clipboard History"*) result FAIL "ai, typed in Arabic letters" "$got" ;;
    "AI | "*) result OK "ai, typed in Arabic letters" "the chats come first" ;;
    *) result FAIL "ai, typed in Arabic letters" "$got" ;;
esac
open_with "ai why is the sky blue"; press Return
wait_for_answer 1; capture "$out/ai-answer.png" "$log"
[ "$(answered)" = 1 ] && last_asked | grep -q '"why is the sky blue"' && result OK "a question" "asked and answered" \
    || result FAIL "a question" "$(last "the AI")"
if ! $wayland; then
    mouse_in_lamhix "$log" 245 142 2; capture "$out/ai-word.png" "$log"; press ctrl+c; sleep 0.5; word=$(clipboard)
    mouse_in_lamhix "$log" 208 142 700 175; capture "$out/ai-part.png" "$log"; press ctrl+c; sleep 0.5; copied=$(clipboard)
    [ "$word" = sky ] && result OK "copy a word" "a double click takes it" || result FAIL "copy a word" "the clipboard has: $word"
    [ "$copied" = $'The sky is blue because air scatters blue light the most.\n\n• Red goes straight on' ] && result OK "copy a part" "what the mouse went over" \
        || result FAIL "copy a part" "the clipboard has: $copied"
    type_text "paint it blue"; mouse_in_lamhix "$log" 60 32 2; capture "$out/ai-typed-word.png" "$log"; press ctrl+c; sleep 0.5; word=$(clipboard)
    mouse_in_lamhix "$log" 60 32 3; press ctrl+c; sleep 0.5; copied=$(clipboard); press Delete
    [ "$word/$copied" = "paint/paint it blue" ] && result OK "select what is typed" "two clicks for a word, three for all" \
        || result FAIL "select what is typed" "the clipboard had: $word/$copied"
    copy $'apple\nbanana\ncherry'; sleep 0.3; press ctrl+v; sleep 0.5; capture "$out/ai-rows.png" "$log"
    mouse_in_lamhix "$log" 70 60 2; press ctrl+c; sleep 0.5; word=$(clipboard); press ctrl+a Delete
    [ "$word" = banana ] && result OK "three lines" "the box grows, and shows each in its own row" \
        || result FAIL "three lines" "the clipboard has: $word"
    copy "$(seq 16000)"; sleep 0.3; press ctrl+v; sleep 1; wheel_up_in_lamhix "$log" 70 60 20; capture "$out/ai-thousands.png" "$log"
    mouse_in_lamhix "$log" 65 32 2; press ctrl+c; sleep 0.5; word=$(clipboard); press ctrl+a Delete
    [[ "$word" =~ ^[0-9]+$ ]] && [ "$word" -lt 15990 ] && result OK "thousands of lines" "the wheel went up to line $word" \
        || result FAIL "thousands of lines" "the clipboard has: ${word:0:60}"
    type_text "$(printf 'many words that go on %.0s' {1..8})to the end"; sleep 0.5; capture "$out/ai-long.png" "$log"; press ctrl+a Delete
    result LOOK "a long text" "ai-long.png: its end is in sight, and nothing is under the icons"
fi
type_text "and at night"; press Return; wait_for_answer 2; capture "$out/ai-more.png" "$log"
grep -q "the AI answered: That was question 2" "$log" && result OK "one more" "with what was said before" \
    || result FAIL "one more" "$(last_asked)"
press Return; sleep 0.8
[ "$(clipboard)" = "That was question 2." ] && result OK "copy the answer" "with Enter" || result FAIL "copy the answer" "the clipboard has: $(clipboard)"
open_with "ai "; capture "$out/ai-again.png" "$log"
press Return; sleep 0.8
[ "$(opened)" = 2 ] && result OK "go on with it" "the last conversation comes back" \
    || result FAIL "go on with it" "see ai-again.png"
if ! $wayland; then check_arrow_back; open_with "ai"; press Return; sleep 0.8; fi

press ctrl+n; sleep 0.6; capture "$out/ai-new.png" "$log"
type_text "name three planets"; press Return; wait_for_answer 3; capture "$out/ai-chats.png" "$log"
last_asked | grep -q "name three planets" && ! last_asked | grep -q "and at night" && result OK "a new chat" "it knows nothing of the other" \
    || result FAIL "a new chat" "$(last_asked)"
before=$(opened); press Tab; sleep 0.6; capture "$out/ai-other.png" "$log"
type_text "and in winter"; press Return; wait_for_answer 4
[ "$(opened)" = $((before + 1)) ] && last_asked | grep -q "and at night" && result OK "the other chat" "Tab goes to it, and it goes on" \
    || result FAIL "the other chat" "$(last_asked)"
"$exe" hide

open_with "ai"; press Return; sleep 0.8
if ! $wayland; then
    before=$(opened); open_with ""; capture "$out/ai-button.png" "$log"; mouse_in_lamhix "$log" 655 30 1; sleep 0.8
    [ "$(opened)" = $((before + 1)) ] && result OK "the AI button" "beside the settings, it opens the chats" || result FAIL "the AI button" "$(tail -1 "$log")"
fi
press ctrl+k Up Return; sleep 0.4; capture "$out/ai-delete.png" "$log"; press Return; sleep 0.8
grep -q "conversation deleted" "$log" && ! grep -q "and in winter" "$chats" && grep -q "name three planets" "$chats" && result OK "delete a chat" "one is gone, the other stays" \
    || result FAIL "delete a chat" "$(head -c 200 "$chats" 2>&1)"
press ctrl+z; sleep 0.8
grep -q "undone: Deleted the chat" "$log" && grep -q "and in winter" "$chats" && result OK "undo it" "it is back" || result FAIL "undo it" "$(tail -1 "$log")"
press ctrl+k Up Return Return; sleep 0.8
"$exe" hide

text="$out/ai-text.txt"; echo "teh sky is blue" >"$text"
close_text ai-text.txt; edit_text "$text"
sleep 5
commands_for_text() {
    in_editor a
    if $wayland; then open_with "ai on"; press Return; else chord F10; fi
    sleep 2
}
commands_for_text; capture "$out/ai-text.png" "$log"
grep -q "commands for 1[56] characters" "$log" && grep -q 'results for "": .*Fix Spelling and Grammar' "$log" && result OK "commands for a text" "they are shown for what is selected" \
    || result FAIL "commands for a text" "$(last "nothing is selected|commands for")"
before=$(answered); type_text "fix"; sleep 0.5; capture "$out/ai-text-typed.png" "$log"; press Return
wait_for_answer $((before + 1)); capture "$out/ai-selected.png" "$log"
if ! grep -q "the AI answered: the sky is blue" "$log"; then
    result FAIL "the selected text" "$(last "nothing is selected|with [0-9]+ characters|the AI")"
else
    result OK "the selected text" "it was read, and the answer shown"
    grep -q "changes shown: 2," "$log" && result OK "what changed" "the word that went and the one that came" \
        || result FAIL "what changed" "$(last "changes shown")"
    press Return; sleep 2
    if [ -n "${ANSWER_GNOME:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" = GNOME ] && [ ! -f "$kept/paste-token" ]; then
        press Tab; type_text " "; press Tab Tab Return; sleep 2.5
    fi
    in_editor s; sleep 0.5
    if grep -q "the sky is blue" "$text"; then
        result OK "replace it" "the file has the answer"
        in_editor a; open_with "undo last"; press Return; sleep 2; in_editor s; sleep 0.5
        grep -q "teh sky is blue" "$text" && result OK "undo it" "the file is as it was" \
            || result FAIL "undo it" "the file says: $(head -c 80 "$text"); $(tail -1 "$log")"
    elif grep -q "this desktop would ask each time" "$log"; then result SKIP "replace it" "this GNOME can't remember the answer to its question"
    else result FAIL "replace it" "the file says: $(head -c 80 "$text"); $(last "could not paste|replaced")"; fi
fi

before=$(answered)
open_with "write with ai"; press Return; sleep 0.8
type_text "a short note"; press Return; wait_for_answer $((before + 1)); capture "$out/ai-write.png" "$log"
press Return; sleep 2; in_editor s; sleep 0.5
if grep -q "Here is a note" "$text"; then result OK "write" "it is in the file"
elif grep -q "this desktop would ask each time" "$log"; then result SKIP "write" "this GNOME can't remember the answer to its question"
else result FAIL "write" "the file says: $(head -c 80 "$text"); $(last_asked)"; fi

copied_picture="$root/assets/lamhix-256.png"
copy_picture "$copied_picture"; before=$(answered)
open_with "ai"; press Return; sleep 0.6; press ctrl+n; sleep 0.4; press ctrl+v; sleep 1.5
capture "$out/ai-picture.png" "$log"; press Return; wait_for_answer $((before + 1)); capture "$out/ai-picture-answer.png" "$log"
grep -q "files attached: 1" "$log" && last_asked | grep -q '"files": 1' && result OK "a picture" "pasted, and sent with the question" \
    || result FAIL "a picture" "$(last "attached|paste") $(last_asked)"
press ctrl+k; sleep 0.4; capture "$out/ai-panel.png" "$log"; press Down Down Return; sleep 2; capture "$out/ai-models.png" "$log"
press Down Return; wait_for_answer $((before + 2)); capture "$out/ai-another-model.png" "$log"
last_asked | grep -q '"model": "pretend:2b"' && result OK "another model" "it answers the same question" || result FAIL "another model" "$(last_asked)"

press ctrl+k Up Up Up Return; sleep 0.5; type_text " of circles"; capture "$out/ai-rename.png" "$log"; press Return; sleep 0.8
press ctrl+k Up Up Return; sleep 0.8; capture "$out/ai-pinned.png" "$log"
grep -q ' of circles"' "$chats" && grep -q '"pinned":true' "$chats" && result OK "name and pin a chat" "both are kept" \
    || result FAIL "name and pin a chat" "$(grep "conversation" "$log" | tail -2 | tr '\n' ' ')"
read -r _ _ x y _ <<<"$(grep -o 'window at .*' "$log" | tail -1)"
if $wayland; then result SKIP "right-click a chat" "no program may click on Wayland"; else
    click $((${x%.*} + 90)) $((${y%.*} + 146)) right; sleep 0.6; capture "$out/ai-right-click.png" "$log"; press Down Return; sleep 0.8
    ! grep -q '"pinned":true' "$chats" && result OK "right-click a chat" "its second action unpins it" || result FAIL "right-click a chat" "see ai-right-click.png"
fi
before=$(opened); press ctrl+f; sleep 0.4; type_text "saturn"; sleep 0.4; capture "$out/ai-find.png" "$log"; press Return; sleep 0.6
grep -q "conversations found" "$log" && [ "$(grep "conversations found" "$log" | tail -1 | grep -c " 1 conversations")" = 1 ] && [ "$(opened)" = $((before + 1)) ] \
    && result OK "find a chat" "by a word in it" || result FAIL "find a chat" "$(last "conversations found")"
"$exe" hide

if ! $mac && ! $wayland; then
    before=$(answered)
    open_with "ai screen"; press Return; sleep 1
    xdotool mousemove 200 200 mousedown 1; sleep 0.2; xdotool mousemove 350 300; sleep 0.2; xdotool mousemove 500 400 mouseup 1; sleep 2
    capture "$out/ai-screen.png" "$log"; type_text "what is this"; press Return; wait_for_answer $((before + 1))
    grep -q "a part of the screen to ask about" "$log" && last_asked | grep -q '"what is this", "files": 1' && result OK "the screen" "the part goes with the question" \
        || result FAIL "the screen" "$(last "screen") $(last_asked)"
    type_text "and this"; capture "$out/ai-screen-button.png" "$log"; press ctrl+s; sleep 1.5; press Escape; sleep 1.5; press ctrl+s; sleep 1.5
    xdotool mousemove 200 200 mousedown 1; sleep 0.2; xdotool mousemove 350 300; sleep 0.2; xdotool mousemove 500 400 mouseup 1; sleep 2
    capture "$out/ai-screen-more.png" "$log"; press Return; wait_for_answer $((before + 2))
    last_asked | grep -q '"what is this", "files": 1.*"and this", "files": 1' && result OK "the screen, in a chat" "it goes into the chat that is open" \
        || result FAIL "the screen, in a chat" "$(grep "screen\|answered" "$log" | tail -2) $(last_asked)"
    "$exe" hide
else
    result SKIP "the screen" "a part of it is picked by hand here"
fi

bin="$out/bin"; mv "$bin/claude" "$bin/claude.kept"
if [ -n "$(command -v claude)" ] || ls "$HOME/.local/bin/claude" "$HOME/.claude/local/claude" "$HOME/.npm-global/bin/claude" \
    "$HOME/.bun/bin/claude" /opt/homebrew/bin/claude /usr/local/bin/claude /usr/bin/claude >/dev/null 2>&1; then
    result SKIP "install Claude Code" "it is on this computer"
    mv "$bin/claude.kept" "$bin/claude"
else
    cat >"$bin/installer" <<EOF
sleep 3; touch "$asked.signed-out"; mv "$bin/claude.kept" "$bin/claude"
EOF
    cat >"$bin/curl" <<EOF
#!/bin/sh
case "\$*" in
    *claude.ai/install.sh*) cat "$bin/installer" ;;
    *) exec "$(command -v curl || echo false)" "\$@" ;;
esac
EOF
    chmod +x "$bin/curl"
    answers_with claude-code
    open_setting "claude code account"; sleep 0.5; capture "$out/ai-install.png" "$log"
    press Return; sleep 1; capture "$out/ai-installing.png" "$log"; sleep 5; capture "$out/ai-installed.png" "$log"
    grep -q "Claude Code is installed" "$log" && result OK "install Claude Code" "from Settings, with its installer" \
        || result FAIL "install Claude Code" "$(last "Claude Code")"
    press Return; sleep 1; capture "$out/ai-signing-in.png" "$log"; sleep 4; capture "$out/ai-signed-in.png" "$log"
    grep -q "signed in to Claude Code" "$log" && [ ! -e "$asked.signed-out" ] && result OK "sign in to it" "with its own sign-in" \
        || result FAIL "sign in to it" "$(last "Claude Code")"
    rm -f "$bin/curl" "$bin/installer" "$asked.signed-out"
fi

set_setting 'ai_added = ["ollama"]'; answers_with ollama
open_setting "add an ai"; press Return; sleep 0.5; capture "$out/ai-add.png" "$log"
press Down Down Down Return; sleep 1
grep -qE '^ai_added = .*"claude-code"' "$test_settings" && grep -q '^ai = "ollama"' "$test_settings" && result OK "add a second AI" "the first one still answers" \
    || result FAIL "add a second AI" "$(grep "^ai" "$test_settings" | paste -sd ' ' -)"
sleep 2; open_setting "model for questions"; press Return; sleep 1.5; capture "$out/ai-several.png" "$log"
press Up Return; sleep 0.8; capture "$out/ai-several-chosen.png" "$log"
grep -q '^ai = "claude-code"' "$test_settings" && result OK "a model of the other" "one list has the models of both" \
    || result FAIL "a model of the other" "$(grep "^ai" "$test_settings" | paste -sd ' ' -)"
before=$(answered)
open_with "ai why is the sky blue"; press Return; wait_for_answer $((before + 1)); capture "$out/ai-claude.png" "$log"
[ "$(answered)" = $((before + 1)) ] && last_asked | grep -q -- "--print" && result OK "Claude Code" "its program was asked" \
    || result FAIL "Claude Code" "$(last "the AI")"

set_setting 'ai_web = true'
before=$(answered); open_with "ai how is the weather"; press Return; wait_for_answer $((before + 1)); capture "$out/ai-web.png" "$log"
last_asked | grep -q "WebSearch" && grep -q "sources: 2" "$log" && result OK "the web" "with the pages it is from" \
    || result FAIL "the web" "$(last "sources:") $(last_asked)"

set_setting 'theme = "dark"'
open_with "ai"; press Return; sleep 0.8; capture "$out/ai-dark-chats.png" "$log"; "$exe" hide; sleep 0.5
commands_for_text; capture "$out/ai-dark-text.png" "$log"; "$exe" hide
result LOOK "in the dark" "ai-dark-chats.png and ai-dark-text.png"

no_made_up_ai
answers_with ollama; open_with "ai is anyone there"; press Return; sleep 1.5; capture "$out/ai-problem.png" "$log"
grep -q "the AI: Ollama isn't running" "$log" && result OK "nobody answers" "it says what to do" || result FAIL "nobody answers" "$(last "the AI")"
close_text ai-text.txt
[ -z "$copied_before" ] || copy "$copied_before"
finish
