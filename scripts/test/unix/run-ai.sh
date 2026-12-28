#!/usr/bin/env bash
# Asking the AI, on macOS and Linux: a question and one more, copying the answer, several
# conversations, a command on selected text and what it changes, writing something new, a
# picture and a part of the screen with a question, other models, and Claude Code. Those who
# answer are made up (scripts/test/ai.py), so it needs no account and sends nothing. About
# two minutes.
#
# It opens a text file in your text editor and changes it: leave the keyboard and the mouse
# alone. The permissions and tools are those of run-interactive.sh, and python3.
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
copied_before=$(clipboard)
log="$out/lamhix-ai.log"; asked="$out/ai-asked.jsonl"; : >"$asked"
fake="$root/scripts/test/ai.py"; port=18766
python3 "$fake" serve $port "$asked" & server=$!
# The stand-in for Claude Code is found first.
bin="$out/ai-bin"; mkdir -p "$bin"
printf '#!/bin/sh\nexec python3 "%s" claude "%s" "$@"\n' "$fake" "$asked" >"$bin/claude"; chmod +x "$bin/claude"
export OLLAMA_HOST="127.0.0.1:$port" PATH="$bin:$PATH"
kept="$data/lamhix-test/chats.json"; rm -f "$kept"
start_lamhix "$log"

answers_with() { # $1 = who answers from now on; the settings are read when Lamhix opens
    "$exe" hide
    { echo "ai = \"$1\""; grep -v '^ai = ' "$test_settings"; } >"$test_settings.new"; mv "$test_settings.new" "$test_settings"
    sleep 1.5
}
answered() { grep -c "the AI answered: " "$log"; }
wait_for_answer() { # $1 = how many there should be by then
    local i; for ((i = 0; i < 50; i++)); do [ "$(answered)" -ge "$1" ] && return 0; sleep 0.2; done; return 1
}
last_asked() { tail -1 "$asked"; }

"$exe" search "why is the sky blue"; sleep 1; "$exe" hide
! grep -F 'results for "why is the sky blue"' "$log" | grep -q "Ollama" && result OK "off at first" "nobody is offered until one is chosen" \
    || result FAIL "off at first" "$(grep -F 'results for "why is the sky blue"' "$log" | tail -1)"
"$exe" search "ai on selected text"; sleep 1; press Return; sleep 1.5; "$exe" hide
grep -q "settings opened" "$log" && result OK "choose one first" "its settings open" || result FAIL "choose one first" "$(tail -1 "$log")"

printf '[hotkeys]\n"cmd:aitext" = "Ctrl+Alt+Shift+F10"\n' >>"$test_settings"
answers_with ollama
"$exe" search "ai why is the sky blue"; sleep 1; press Return
wait_for_answer 1; sleep 0.5; capture "$out/ai-answer.png" "$log"
[ "$(answered)" = 1 ] && last_asked | grep -q '"why is the sky blue"' && result OK "a question" "asked and answered" \
    || result FAIL "a question" "$(grep "the AI" "$log" | tail -1)"
# A part of the answer, and of what is typed: its first line is 142 below the top.
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    mouse_in_lamhix "$log" 245 142 2; capture "$out/ai-word.png" "$log"; press ctrl+c; sleep 0.5; word=$(clipboard)
    mouse_in_lamhix "$log" 208 142 700 175; capture "$out/ai-part.png" "$log"; press ctrl+c; sleep 0.5; part=$(clipboard)
    [ "$word" = sky ] && result OK "copy a word" "a double click takes it" || result FAIL "copy a word" "the clipboard has: $word"
    [ "$part" = $'The sky is blue because air scatters blue light the most.\n\n• Red goes straight on' ] && result OK "copy a part" "what the mouse went over" \
        || result FAIL "copy a part" "the clipboard has: $part"
    type_text "paint it blue"; mouse_in_lamhix "$log" 60 32 2; capture "$out/ai-typed-word.png" "$log"; press ctrl+c; sleep 0.5; word=$(clipboard)
    mouse_in_lamhix "$log" 60 32 3; press ctrl+c; sleep 0.5; part=$(clipboard); press Delete
    [ "$word/$part" = "paint/paint it blue" ] && result OK "select what is typed" "two clicks for a word, three for all" \
        || result FAIL "select what is typed" "the clipboard had: $word/$part"
fi
type_text "and at night"; press Return; wait_for_answer 2; sleep 0.5; capture "$out/ai-more.png" "$log"
grep -q "the AI answered: That was question 2" "$log" && result OK "one more" "with what was said before" \
    || result FAIL "one more" "$(last_asked)"
press Return; sleep 0.8
[ "$(clipboard)" = "That was question 2." ] && result OK "copy the answer" "with Enter" || result FAIL "copy the answer" "the clipboard has: $(clipboard)"
"$exe" search "ai "; sleep 1; capture "$out/ai-again.png" "$log"
press Return; sleep 0.8
[ "$(grep -c "conversation opened" "$log")" = 2 ] && result OK "go on with it" "the last conversation comes back" \
    || result FAIL "go on with it" "see ai-again.png"
# The arrow at the top goes back to the search, which stays open.
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    mouse_in_lamhix "$log" 26 31 1; type_text "6*7"; sleep 0.4; capture "$out/ai-back.png" "$log"
    grep -A9 "back with the arrow" "$log" | grep -q 'results for "6\*7": 42'  && result OK "the arrow back" "from a chat to the search" \
        || result FAIL "the arrow back" "see ai-back.png"
    "$exe" search "ai"; sleep 1; press Return; sleep 0.8
fi

# Another conversation, and between the two in the list on the left.
opened() { grep -c "conversation opened" "$log"; }
press ctrl+n; sleep 0.6; capture "$out/ai-new.png" "$log"
type_text "name three planets"; press Return; wait_for_answer 3; sleep 0.5; capture "$out/ai-chats.png" "$log"
last_asked | grep -q "name three planets" && ! last_asked | grep -q "and at night" && result OK "a new chat" "it knows nothing of the other" \
    || result FAIL "a new chat" "$(last_asked)"
before=$(opened); press Tab; sleep 0.6; capture "$out/ai-other.png" "$log"
type_text "and in winter"; press Return; wait_for_answer 4; sleep 0.5
[ "$(opened)" = $((before + 1)) ] && last_asked | grep -q "and at night" && result OK "the other chat" "Tab goes to it, and it goes on" \
    || result FAIL "the other chat" "$(last_asked)"
"$exe" hide

# They are there after a restart, and gone once deleted.
start_lamhix "$log"
printf '[hotkeys]\n"cmd:aitext" = "Ctrl+Alt+Shift+F10"\n' >>"$test_settings"; answers_with ollama
"$exe" search "ai"; sleep 1; press Return; sleep 0.8; capture "$out/ai-kept.png" "$log"
grep -q "conversation opened" "$log" && grep -q "and in winter" "$kept" && grep -q "name three planets" "$kept" && result OK "kept" "both are there after a restart" \
    || result FAIL "kept" "$(head -c 200 "$kept" 2>&1)"
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    before=$(grep -c "conversation opened" "$log"); "$exe" search ""; sleep 0.8; capture "$out/ai-button.png" "$log"; mouse_in_lamhix "$log" 655 30 1; sleep 0.8
    [ "$(grep -c "conversation opened" "$log")" = $((before + 1)) ] && result OK "the AI button" "beside the settings, it opens the chats" || result FAIL "the AI button" "$(tail -1 "$log")"
fi
press ctrl+k Up Return; sleep 0.4; capture "$out/ai-delete.png" "$log"; press Return; sleep 0.8
grep -q "conversation deleted" "$log" && ! grep -q "and in winter" "$kept" && grep -q "name three planets" "$kept" && result OK "delete a chat" "one is gone, the other stays" \
    || result FAIL "delete a chat" "$(grep -c "conversation deleted" "$log") deleted; $(head -c 200 "$kept" 2>&1)"
press ctrl+z; sleep 0.8
grep -q "undone: Deleted the chat" "$log" && grep -q "and in winter" "$kept" && result OK "undo it" "it is back" || result FAIL "undo it" "$(tail -1 "$log")"
press ctrl+k Up Return Return; sleep 0.8
"$exe" hide

# A command on the text selected in an editor, and the answer in its place.
text="$out/ai-text.txt"; echo "teh sky is blue" >"$text"
# One that a run before left open would have its old text.
close_text() { [ "$(uname)" != Darwin ] || osascript -e 'tell application "TextEdit" to close (every document whose name is "ai-text.txt") saving no' >/dev/null 2>&1; }
close_text
if [ "$(uname)" = Darwin ]; then open -e "$text"; else "${TEXT_EDITOR:-xdg-open}" "$text" >/dev/null 2>&1 & fi
sleep 5
in_editor() { # $1 = a letter, pressed with Ctrl, or Cmd on macOS
    if [ "$(uname)" = Darwin ]; then osascript -e "tell application \"System Events\" to keystroke \"$1\" using command down" >/dev/null
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then wtype -M ctrl "$1" -m ctrl; else xdotool key "ctrl+$1"; fi
    sleep 0.6
}
# The commands for the selected text: by their hotkey, or by name where a hotkey is the
# desktop's to give.
commands_for_text() {
    in_editor a
    if [ -n "${WAYLAND_DISPLAY:-}" ]; then "$exe" search "ai on"; sleep 1; press Return; else chord F10; fi
    sleep 2
}
commands_for_text; capture "$out/ai-text.png" "$log"
grep -q "commands for 1[56] characters" "$log" && grep -q 'results for "": .*Fix Spelling and Grammar' "$log" && result OK "commands for a text" "they are shown for what is selected" \
    || result FAIL "commands for a text" "$(grep -E "nothing is selected|commands for" "$log" | tail -1)"
type_text "fix"; sleep 0.5; capture "$out/ai-text-typed.png" "$log"; press Return
wait_for_answer 1; sleep 0.8; capture "$out/ai-selected.png" "$log"
if ! grep -q "the AI answered: the sky is blue" "$log"; then
    result FAIL "the selected text" "$(grep -E "nothing is selected|with [0-9]+ characters|the AI" "$log" | tail -1)"
else
    result OK "the selected text" "it was read, and the answer shown"
    grep -q "changes shown: 2," "$log" && result OK "what changed" "the word that went and the one that came" \
        || result FAIL "what changed" "$(grep "changes shown" "$log" | tail -1)"
    press Return; sleep 2
    # The first time, GNOME asks whether Lamhix may press keys.
    if [ -n "${ANSWER_GNOME:-}" ] && [ "${XDG_CURRENT_DESKTOP:-}" = GNOME ] && [ ! -f "$data/lamhix-test/paste-token" ]; then
        press Tab; type_text " "; press Tab Tab Return; sleep 2.5
    fi
    in_editor s; sleep 0.5
    if grep -q "the sky is blue" "$text"; then
        result OK "replace it" "the file has the answer"
        # While the new text is selected, the old one can take its place.
        in_editor a; "$exe" search "undo last"; sleep 1; press Return; sleep 2; in_editor s; sleep 0.5
        grep -q "teh sky is blue" "$text" && result OK "undo it" "the file is as it was" \
            || result FAIL "undo it" "the file says: $(head -c 80 "$text"); $(tail -1 "$log")"
    elif grep -q "this desktop would ask each time" "$log"; then result SKIP "replace it" "this GNOME can't remember the answer to its question"
    else result FAIL "replace it" "the file says: $(head -c 80 "$text"); $(grep "could not paste\|replaced" "$log" | tail -1)"; fi
fi

# With nothing to begin with it writes, and that goes where the cursor is.
before=$(answered)
"$exe" search "write with ai"; sleep 1; press Return; sleep 0.8
type_text "a short note"; press Return; wait_for_answer $((before + 1)); sleep 0.5; capture "$out/ai-write.png" "$log"
press Return; sleep 2; in_editor s; sleep 0.5
if grep -q "Here is a note" "$text"; then result OK "write" "it is in the file"
elif grep -q "this desktop would ask each time" "$log"; then result SKIP "write" "this GNOME can't remember the answer to its question"
else result FAIL "write" "the file says: $(head -c 80 "$text"); $(last_asked)"; fi

# A picture goes with a question, and another model can answer it.
copied_picture="$root/assets/lamhix-256.png"
copy_picture "$copied_picture"; before=$(answered)
"$exe" search "ai"; sleep 1; press Return; sleep 0.6; press ctrl+n; sleep 0.4; press ctrl+v; sleep 1.5
capture "$out/ai-picture.png" "$log"; press Return; wait_for_answer $((before + 1)); sleep 0.5; capture "$out/ai-picture-answer.png" "$log"
grep -q "files attached: 1" "$log" && last_asked | grep -q '"files": 1' && result OK "a picture" "pasted, and sent with the question" \
    || result FAIL "a picture" "$(grep "attached\|paste" "$log" | tail -1) $(last_asked)"
press ctrl+k; sleep 0.4; capture "$out/ai-panel.png" "$log"; press Down Down Return; sleep 2; capture "$out/ai-models.png" "$log"
press Down Return; wait_for_answer $((before + 2)); sleep 0.5; capture "$out/ai-another-model.png" "$log"
last_asked | grep -q '"model": "pretend:2b"' && result OK "another model" "it answers the same question" || result FAIL "another model" "$(last_asked)"

press ctrl+k Up Up Up Return; sleep 0.5; type_text " of circles"; capture "$out/ai-rename.png" "$log"; press Return; sleep 0.8
press ctrl+k Up Up Return; sleep 0.8; capture "$out/ai-pinned.png" "$log"
grep -q ' of circles"' "$kept" && grep -q '"pinned":true' "$kept" && result OK "name and pin a chat" "both are kept" \
    || result FAIL "name and pin a chat" "$(grep "conversation" "$log" | tail -2 | tr '\n' ' ')"
# A right-click on a chat has only what is about all of it: rename, pin, settings, delete.
read -r _ _ x y _ <<<"$(grep -o 'window at .*' "$log" | tail -1)"
if [ -n "${WAYLAND_DISPLAY:-}" ]; then result SKIP "right-click a chat" "no program may click on Wayland"; else
    click $((${x%.*} + 90)) $((${y%.*} + 146)) right; sleep 0.6; capture "$out/ai-right-click.png" "$log"; press Down Return; sleep 0.8
    ! grep -q '"pinned":true' "$kept" && result OK "right-click a chat" "its second action unpins it" || result FAIL "right-click a chat" "see ai-right-click.png"
fi
before=$(opened); press ctrl+f; sleep 0.4; type_text "saturn"; sleep 0.4; capture "$out/ai-find.png" "$log"; press Return; sleep 0.6
grep -q "conversations found" "$log" && [ "$(grep "conversations found" "$log" | tail -1 | grep -c " 1 conversations")" = 1 ] && [ "$(opened)" = $((before + 1)) ] \
    && result OK "find a chat" "by a word in it" || result FAIL "find a chat" "$(grep "conversations found" "$log" | tail -1)"
"$exe" hide

# A part of the screen with a question. Elsewhere it is picked in the desktop's own dialog.
if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
    before=$(answered)
    "$exe" search "ai screen"; sleep 1; press Return; sleep 1
    xdotool mousemove 200 200 mousedown 1; sleep 0.2; xdotool mousemove 350 300; sleep 0.2; xdotool mousemove 500 400 mouseup 1; sleep 2
    capture "$out/ai-screen.png" "$log"; type_text "what is this"; press Return; wait_for_answer $((before + 1)); sleep 0.5
    grep -q "a part of the screen to ask about" "$log" && last_asked | grep -q '"what is this", "files": 1' && result OK "the screen" "the part goes with the question" \
        || result FAIL "the screen" "$(grep "screen" "$log" | tail -1) $(last_asked)"
    # From the chat: what is typed stays, and so does the chat, also when nothing is picked.
    type_text "and this"; capture "$out/ai-screen-button.png" "$log"; press ctrl+s; sleep 1.5; press Escape; sleep 1.5; press ctrl+s; sleep 1.5
    xdotool mousemove 200 200 mousedown 1; sleep 0.2; xdotool mousemove 350 300; sleep 0.2; xdotool mousemove 500 400 mouseup 1; sleep 2
    capture "$out/ai-screen-more.png" "$log"; press Return; wait_for_answer $((before + 2)); sleep 0.5
    last_asked | grep -q '"what is this", "files": 1.*"and this", "files": 1' && result OK "the screen, in a chat" "it goes into the chat that is open" \
        || result FAIL "the screen, in a chat" "$(grep "screen\|answered" "$log" | tail -2) $(last_asked)"
    "$exe" hide
else
    result SKIP "the screen" "a part of it is picked by hand here"
fi

# Where Claude Code is missing, Lamhix installs it and lets it sign in. The installer is
# made up: curl gives it for claude.ai, and works as ever for the rest.
mv "$bin/claude" "$bin/claude.kept"; hash -r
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
    "$exe" search "lamhix settings"; sleep 1; press Return; sleep 1; press Tab Tab Tab Tab Tab Tab; sleep 1; press Down Down Down Down Down; sleep 0.3; capture "$out/ai-install.png" "$log"
    press Return; sleep 1; capture "$out/ai-installing.png" "$log"; sleep 5; capture "$out/ai-installed.png" "$log"
    grep -q "Claude Code is installed" "$log" && result OK "install Claude Code" "from Settings, with its installer" \
        || result FAIL "install Claude Code" "$(grep "Claude Code" "$log" | tail -1)"
    press Return; sleep 1; capture "$out/ai-signing-in.png" "$log"; sleep 4; capture "$out/ai-signed-in.png" "$log"
    grep -q "signed in to Claude Code" "$log" && [ ! -e "$asked.signed-out" ] && result OK "sign in to it" "with its own sign-in" \
        || result FAIL "sign in to it" "$(grep "Claude Code" "$log" | tail -1)"
    rm -f "$bin/curl" "$bin/installer" "$asked.signed-out"
fi

before=$(answered)
answers_with claude-code
"$exe" search "ai why is the sky blue"; sleep 1; press Return
wait_for_answer $((before + 1)); sleep 0.5; capture "$out/ai-claude.png" "$log"
[ "$(answered)" = $((before + 1)) ] && last_asked | grep -q -- "--print" && result OK "Claude Code" "its program was asked" \
    || result FAIL "Claude Code" "$(grep "the AI" "$log" | tail -1)"

# With the web, the pages it is from are below the answer.
{ echo 'ai_web = true'; cat "$test_settings"; } >"$test_settings.new"; mv "$test_settings.new" "$test_settings"; "$exe" hide; sleep 1.5
before=$(answered); "$exe" search "ai how is the weather"; sleep 1; press Return; wait_for_answer $((before + 1)); sleep 0.5; capture "$out/ai-web.png" "$log"
last_asked | grep -q "WebSearch" && grep -q "sources: 2" "$log" && result OK "the web" "with the pages it is from" \
    || result FAIL "the web" "$(grep "sources:" "$log" | tail -1) $(last_asked)"

# Both again in the dark, to look at.
"$exe" hide; { echo 'theme = "dark"'; cat "$test_settings"; } >"$test_settings.new"; mv "$test_settings.new" "$test_settings"
"$exe" search "ai"; sleep 1; press Return; sleep 0.8; capture "$out/ai-dark-chats.png" "$log"; "$exe" hide; sleep 0.5
commands_for_text; capture "$out/ai-dark-text.png" "$log"; "$exe" hide
result LOOK "in the dark" "ai-dark-chats.png and ai-dark-text.png"

kill $server 2>/dev/null; wait $server 2>/dev/null
answers_with ollama; "$exe" search "ai is anyone there"; sleep 1; press Return; sleep 1.5; capture "$out/ai-problem.png" "$log"
grep -q "the AI: Ollama isn't running" "$log" && result OK "nobody answers" "it says what to do" || result FAIL "nobody answers" "$(grep "the AI" "$log" | tail -1)"

"$exe" hide; pkill -f -- "$exe --hidden"; close_text
[ -n "$copied_before" ] && copy "$copied_before"
[ $fails = 0 ]
