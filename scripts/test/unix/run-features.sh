#!/usr/bin/env bash
# More checks that need key presses, on macOS and Linux: copying an answer, the clipboard
# history, short names, hotkeys, ending a program, updating an extension of the store, the
# welcome tour, and copying between two computers (two copies of
# Lamhix on this one, over 127.0.0.1 only). About two minutes; nothing to click.
#
# Leave the keyboard and the mouse alone while it runs. It uses the clipboard and puts the
# text that was on it back. The permissions and tools are those of run-interactive.sh, and
# on Linux xclip, xsel or wl-clipboard.
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
copied_before=$(clipboard)
log="$out/lamhix-features.log"
rm -f "$data/lamhix-test/clipboard.json"

# Notes as the store had it once, to see Lamhix bring it up to date.
old="$out/old-store"; rm -rf "$old"; mkdir -p "$old/notes"
python3 - "$root/crates/lamhix-core/src/store.json" "$old/notes" <<'PY'
import json, pathlib, re, sys
listed, home = sys.argv[1], pathlib.Path(sys.argv[2])
files = next(e["files"] for e in json.load(open(listed, encoding="utf-8"))["extensions"] if e["id"] == "notes")
(home / "extension.toml").write_text(re.sub(r"(?m)^version = \d+", "version = 1", files["extension.toml"]), encoding="utf-8")
(home / "main.js").write_text('export const search = () => [{ title: "The old one" }];')
(home / ".from-store").write_text("extension.toml\nmain.js")
PY
start_lamhix "$log" "$old"
grep -q "extension notes is up to date again" "$log" && ! grep -q "The old one" "$root/target/extensions/notes/main.js" \
    && result OK "extension update" "an old Notes was replaced by the store's" \
    || result FAIL "extension update" "no 'extension notes is up to date again' in the log"

open_with() { "$exe" hide; "$exe" search "$1"; sleep 0.8; }
last_results() { grep -F "results for \"$1\": " "$log" | tail -1 | sed 's/.*": //'; }

open_with "6*7"; press Return; sleep 0.6
[ "$(clipboard)" = 42 ] && result OK "copy an answer" "6*7 put 42 on the clipboard" || result FAIL "copy an answer" "the clipboard has: $(clipboard)"

# A click beside the window hides it, the first time it opens and after that.
beside() { # $1 = the log
    local x y; read -r _ _ x y _ <<<"$(grep -o 'window at .*' "$1" | tail -1)"
    click $((${x%.*} - 40)) $((${y%.*} + 200)); sleep 1
}
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    stays=; other=
    # A click on an empty desktop changes nothing in i3 and dwm, so there is a window there.
    if [ "$(uname)" = Linux ] && command -v mousepad >/dev/null; then
        "$exe" hide; mousepad --disable-server >/dev/null 2>&1 & other=$!; sleep 3
    fi
    for _ in 1 2 3; do
        "$exe" show; sleep 1; [ "$(shown)" = true ] || stays="$stays not-open"
        beside "$log"; [ "$(shown)" = false ] || stays="$stays open"
    done
    [ -z "$stays" ] && result OK "a click beside it" "hides it, three times" || result FAIL "a click beside it" "after it:$stays"
    "$exe" hide; [ -z "$other" ] || kill "$other" 2>/dev/null
    # An app that opens right after it has the keyboard, also where nothing else was open.
    if [ -n "$other" ]; then
        without=0; sleep 0.5
        for _ in 1 2 3 4 5; do
            "$exe" show; sleep 0.8; "$exe" hide; sleep 0.3
            mousepad --disable-server >/dev/null 2>&1 & other=$!; sleep 2
            xdotool getwindowfocus getwindowname 2>/dev/null | grep -qi mousepad || without=$((without + 1))
            kill "$other"; wait "$other" 2>/dev/null; sleep 0.3
        done
        [ $without = 0 ] && result OK "an app after it" "has the keyboard, five times" || result FAIL "an app after it" "$without of 5 times without the keyboard"
    fi
fi

# On macOS as an app too, opened once more while it runs: that is how Finder and the Dock
# show it, and a click beside it hides it then as well.
if [ "$(uname)" = Darwin ]; then (
    app="$root/target/again/Lamhix.app"; rm -rf "$app"; mkdir -p "$app/Contents/MacOS"
    cp "$exe" "$app/Contents/MacOS/lamhix"
    sed "s/VERSION/0.0.0/g" "$root/packaging/macos/Info.plist" >"$app/Contents/Info.plist"
    codesign --force --sign - "$app" 2>/dev/null
    export LAMHIX_INSTANCE=again; log="$out/lamhix-again.log"; : >"$log"
    again() { open --env LAMHIX_INSTANCE=again --env LAMHIX_SETTINGS="$test_settings" --stderr "$log" "$app" "$@"; }
    again --args --hidden; sleep 5
    again; sleep 2; first=$(shown); beside "$log"; second=$(shown)
    again; sleep 2; third=$(shown); beside "$log"; fourth=$(shown)
    pkill -f "$app/Contents/MacOS/lamhix"; rm -rf "$data/lamhix-again"
    echo "$first $second $third $fourth" >"$out/again.txt"
    [ "$first $second $third $fourth" = "true false true false" ]
) && result OK "opened from Finder" "and hidden by a click beside it, twice" \
  || result FAIL "opened from Finder" "shown and hidden: $(cat "$out/again.txt")"
fi

# GNOME tells no app what others copy.
sees_copies=true; ! grep -q "copies are seen only while" "$log" || sees_copies=false
copied() { # like result, for what needs to see copies
    if [ "$1" = FAIL ] && ! $sees_copies; then result SKIP "$2" "this desktop hides copies from other apps"
    else result "$@"; fi
}

copy "first copied text"; sleep 1.5; copy "second copied text"; sleep 1.5
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    open_with "clip "; mouse_in_lamhix "$log" 26 31 1; type_text "6*8"; sleep 0.4; capture "$out/features-back.png" "$log"
    grep -q "back with the arrow" "$log" && [ "$(last_results "6*8" | cut -c1-2)" = 48 ] && result OK "the arrow back" "from the clipboard history" \
        || result FAIL "the arrow back" "see features-back.png"
fi
open_with "clip "; capture "$out/features-clipboard.png" "$log"
got=$(last_results "clip ")
[[ "$got" == "second copied text | first copied text"* ]] && result OK "clipboard history" "$got" || copied FAIL "clipboard history" "it lists: $got"
# The second action copies without pasting.
press Down ctrl+k Down Return; sleep 0.8
[ "$(clipboard)" = "first copied text" ] && result OK "copy from it" "the older text is on the clipboard again" || copied FAIL "copy from it" "the clipboard has: $(clipboard)"
if [ "$(uname)" = Darwin ]; then
    osascript -e "set the clipboard to (read (POSIX file \"$root/assets/lamhix-256.png\") as «class PNGf»)"; sleep 2
    grep -q "copied image: 256 x 256" "$log" && result OK "a copied image" "it is in the history" || result FAIL "a copied image" "no 'copied image: 256 x 256' in the log"
    # An app empties the clipboard first, and may take a while to put something there.
    osascript -l JavaScript -e "ObjC.import('AppKit'); const board = \$.NSPasteboard.generalPasteboard; board.clearContents; delay(1.2); board.setStringForType('copied slowly', 'public.utf8-plain-text')" >/dev/null; sleep 1.5
    grep -q "copied slowly" "$data/lamhix-test/clipboard.json" && result OK "a slow copy" "it is in the history" || result FAIL "a slow copy" "it is not in $data/lamhix-test/clipboard.json"
fi
open_with "clear clipboard history"; press Return Return; sleep 1
grep -q "clipboard history cleared" "$log" && ! grep -q "first copied" "$data/lamhix-test/clipboard.json" 2>/dev/null \
    && result OK "clear the history" "nothing of it is left on the disk" || result FAIL "clear the history" "see $data/lamhix-test/clipboard.json"

# The last two actions are Set hotkey and Set short name.
open_with "stamp"; press ctrl+k Up Return; type_text "qq"; press Return; sleep 0.5
open_with "qq"; got=$(last_results "qq")
[[ "$got" == stamp* ]] && result OK "short name" "qq finds stamp first" || result FAIL "short name" "qq finds: $got"
# With a space after it, the page it is for opens and the rest is typed there.
open_with "clipboard history"; press ctrl+k Up Return; type_text "hh"; press Return; sleep 0.5
open_with ""; type_text "hh zz"; sleep 0.5; capture "$out/features-name.png" "$log"
grep -qF 'results for "clip zz": ' "$log" && result OK "and a space" "hh zz is clip zz" || result FAIL "and a space" "$(grep "results for" "$log" | tail -1)"
"$exe" hide

if grep -q "no hotkeys on this desktop" "$log"; then
    result SKIP "hotkeys" "apps can't have them on this desktop"
else
    # The third opens it only if the second closed it.
    before=$(grep -c "first frame" "$log")
    chord F11; sleep 1; chord F11; sleep 1; chord F11; sleep 1
    opened=$(($(grep -c "first frame" "$log") - before)); "$exe" hide; sleep 0.5
    [ $opened = 2 ] && result OK "open, then close" "with its hotkey" \
        || result FAIL "open, then close" "three presses opened it $opened times, not two"
    open_with "f downloads"; press ctrl+k Up Up Return; sleep 0.5; chord F10; sleep 0.8
    capture "$out/features-hotkey.png" "$log"; press Escape; "$exe" hide
    # One that only opens Lamhix: a snippet would land in the terminal.
    open_with "search files"; press ctrl+k Up Up Return; sleep 0.5; chord F9; sleep 0.8; press Escape; "$exe" hide
    grep -qE '^"mode:files" = ".*F9"' "$test_settings" && result OK "set a hotkey" "from the actions, saved at once" \
        || result FAIL "set a hotkey" "no mode:files in $test_settings"
    chord F9; sleep 1
    grep -q "hotkey for mode:files$" "$log" && result OK "use it" "it works with Lamhix closed" || result FAIL "use it" "no 'hotkey for mode:files' in the log"
    "$exe" hide
    # An app that says it was opened, which linux/try.sh installs.
    if [ -n "${PROBE:-}" ]; then
        open_with "hotkey probe"; press ctrl+k Up Up Return; sleep 0.5; chord F8; sleep 0.8; press Escape; "$exe" hide
        rm -f "$PROBE"; chord F8; sleep 2
        [ -f "$PROBE" ] && result OK "open an app" "with a hotkey of its own, Lamhix closed" \
            || result FAIL "open an app" "$(grep "hotkey" "$log" | tail -1)"
    fi
fi

port=18765
python3 -c "import socket, time; s = socket.create_server(('127.0.0.1', $port)); time.sleep(120)" & server=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do
    python3 -c "import socket; socket.create_connection(('127.0.0.1', $port), 1)" 2>/dev/null && break
    sleep 0.5
done
open_with "port $port"; sleep 0.5; capture "$out/features-port.png" "$log"
press Return; sleep 0.4; kill -0 $server 2>/dev/null; asked=$?
press Return; sleep 1.5
if [ $asked = 0 ] && ! kill -0 $server 2>/dev/null; then result OK "end a program" "port $port, after a second Enter"; else
    result FAIL "end a program" "it lists: $(last_results "port $port")"; kill $server 2>/dev/null
fi
wait $server 2>/dev/null

"$exe" hide; pkill -f -- "$exe --hidden"

# The welcome tour of a new install, in a data folder of its own.
(
    export LAMHIX_INSTANCE=test-welcome LAMHIX_WELCOME=1
    rm -rf "$data/lamhix-test-welcome"
    log="$out/lamhix-welcome.log"; start_lamhix "$log"
    # On macOS the first page is about what it asks you to allow.
    if [ "$(uname)" = Darwin ]; then
        capture "$out/features-permissions.png" "$log"
        beside "$log"; hidden=$([ "$(shown)" = false ] && echo yes)
    fi
    # It opens by itself. Opened again it goes on where it was, and the log says where it is.
    "$exe" hide; sleep 0.5; "$exe" show; sleep 1; capture "$out/features-welcome.png" "$log"
    cp "$test_settings" "$out/welcome-settings.toml"
    # Seven steps on macOS, six elsewhere.
    for page in 2 3 4 5 6 7 8 9; do
        press Return; sleep 0.6
        grep -q "welcome tour done" "$log" && break
        capture "$out/features-welcome-$page.png" "$log"
    done
    "$exe" hide; pkill -f -- "$exe --hidden"; sleep 0.5; rm -rf "$data/lamhix-test-welcome"
    grep -q "welcome tour done" "$log" && { [ "$(uname)" != Darwin ] || [ "$hidden" = yes ]; }
) && result OK "welcome tour" "Enter goes through all of it" || result FAIL "welcome tour" "no 'welcome tour done' in lamhix-welcome.log, or on macOS a click beside it didn't hide it"

# What's new, the first time it opens after an update, with the lines of CHANGELOG.md from a
# stand-in for GitHub. Once it is read, the next start doesn't show it.
(
    export LAMHIX_INSTANCE=test-news LAMHIX_WELCOME=1 LAMHIX_UPDATE_API=http://127.0.0.1:18767
    python3 "$root/scripts/test/release.py" 18767 & release=$!
    rm -rf "$data/lamhix-test-news"; mkdir -p "$data/lamhix-test-news"
    echo '{"tour": true, "version": "0.1.0"}' >"$data/lamhix-test-news/welcome.json"
    log="$out/lamhix-news.log"; start_lamhix "$log"
    "$exe" show; sleep 1; capture "$out/features-news.png" "$log"
    press Return; sleep 0.6; "$exe" hide
    again="$out/lamhix-news-again.log"; start_lamhix "$again"
    pkill -f -- "$exe --hidden"; kill $release; sleep 0.5; rm -rf "$data/lamhix-test-news"
    grep -q "what's new in .*: [1-9][0-9]* notes" "$log" && grep -q "what's new in .* read" "$log" && grep -q "welcome: Nothing" "$again"
) && result OK "what's new" "after an update, once" || result FAIL "what's new" "see features-news.png, lamhix-news.log and lamhix-news-again.log"

if grep -q "no hotkeys on this desktop" "$out/lamhix-welcome.log"; then
    result SKIP "ready hotkeys" "apps can't have them on this desktop"
elif grep -q '^"mode:clipboard" = ' "$out/welcome-settings.toml"; then
    result OK "ready hotkeys" "$(grep -E '^("mode:clipboard"|"cmd:|mouse_keys)' "$out/welcome-settings.toml" | paste -sd ' ' -)"
else result FAIL "ready hotkeys" "$(grep -E "no ready hotkey" "$out/lamhix-welcome.log" | paste -sd ' ' -)"; fi

# Two computers: "Desk" is the test copy, "Laptop" a second one that doesn't send, as both see
# the same clipboard.
second="$root/target/second/lamhix"; mkdir -p "${second%/*}"; cp "$exe" "$second"
desk_settings="$test_settings"; laptop_settings="$root/target/laptop/settings.toml"
rm -rf "${laptop_settings%/*}" "$root/target/backups"; mkdir -p "${laptop_settings%/*}"
desk_log="$out/lamhix-desk.log"; laptop_log="$out/lamhix-laptop.log"
base="$root/scripts/test/settings.toml"
{ echo "share_copies = true"; cat "$base"; } >"$desk_settings"
{ echo "share_copies = false"; sed 's/F11/F8/' "$base"; } >"$laptop_settings"
for one in test test2; do
    rm -rf "$data/lamhix-$one/devices.json" "$data/lamhix-$one/sync.json" "$data/lamhix-$one/received" "$data/lamhix-$one/"clipboard*.json
done
desk() { LAMHIX_INSTANCE=test LAMHIX_SETTINGS="$desk_settings" "$exe" "$@"; }
laptop() { LAMHIX_INSTANCE=test2 LAMHIX_SETTINGS="$laptop_settings" "$second" "$@"; }
export LAMHIX_BIND=127.0.0.1 RUST_LOG=lamhix=debug,lamhix_core=info,lamhix_link=debug
LAMHIX_NAME=Desk desk --hidden 2>"$desk_log" & LAMHIX_NAME=Laptop laptop --hidden 2>"$laptop_log" &
sleep 6
wait_for() { # $1 = log, $2 = what it should say, $3 = seconds
    local i
    for ((i = 0; i < $3 * 5; i++)); do grep -qE -- "$2" "$1" && return 0; sleep 0.2; done
    return 1
}
desk search "connect another computer"; sleep 0.8; press Return Return; sleep 0.8
capture "$out/features-code.png" "$desk_log"
code=$(grep -oE "code [0-9]{6} at" "$desk_log" | tail -1 | grep -oE "[0-9]{6}")
desk hide; laptop search "connect another computer"; sleep 0.8; press Return Down Return; sleep 0.5
type_text "$code 127.0.0.1"; press Return
if wait_for "$laptop_log" "paired with Desk" 10 && wait_for "$desk_log" "paired with Laptop" 5; then
    result OK "connect two computers" "with a code of six digits"
    laptop hide; copy "a text from the desk"
    wait_for "$laptop_log" "20 characters from Desk" 8 && result OK "a copied text arrives" "by itself" || copied FAIL "a copied text arrives" "see lamhix-desk.log and lamhix-laptop.log"
    laptop search "clip "; sleep 0.8; press Tab; sleep 0.6; capture "$out/features-other.png" "$laptop_log"
    got=$(grep -o 'results for "clip ": .*' "$laptop_log" | tail -1)
    [[ "$got" == *"a text from the desk"* ]] && result OK "the other's list" "Tab in the clipboard history shows it" || copied FAIL "the other's list" "$got"
    # What is taken from there is the last copy here too: on the clipboard, and first in the
    # list. The second action copies without pasting.
    laptop hide; copy "a text from here"; sleep 2
    laptop search "clip "; sleep 0.8; press Tab; sleep 0.6; press Down ctrl+k Down Return; sleep 1.5
    laptop search "clip "; sleep 0.8; capture "$out/features-taken.png" "$laptop_log"; laptop hide
    got=$(grep -o 'results for "clip ": .*' "$laptop_log" | tail -1)
    [ "$(clipboard)" = "a text from the desk" ] && [[ "$got" == *': a text from the desk | a text from here'* ]] \
        && result OK "take it from there" "it is the last copy here too" || copied FAIL "take it from there" "the clipboard has: $(clipboard); $got"
    # Files come over when they are asked for, and once. Linux sends none.
    if [ "$(uname)" = Darwin ]; then
        note="$out/a note.txt"; echo "from the desk" >"$note"
        for time in 1 2; do
            laptop hide; osascript -e "set the clipboard to (POSIX file \"$note\")"; sleep 2
            laptop search "clip "; sleep 0.8; press Tab; sleep 0.6; press ctrl+k Down Return; sleep 2.5
        done
        got=$(osascript -e "POSIX path of (the clipboard as «class furl»)" 2>&1)
        [[ "$got" == */received/* ]] && cmp -s "$got" "$note" && result OK "a copied file" "it came over" || result FAIL "a copied file" "the clipboard has: $got"
        [ "$(grep -c "it is here already" "$laptop_log")" = 1 ] && result OK "the same file again" "it isn't sent twice" || result FAIL "the same file again" "see lamhix-laptop.log"
        rm -f "$note"
    fi
    # The same snippets and scripts on both, and nothing else: chosen on Desk first, in the file,
    # then on Laptop, in the settings.
    laptop hide
    { echo 'keep_alike = ["snippets", "scripts"]'; grep -v "^accent" "$desk_settings"; } >"$desk_settings.new"; mv "$desk_settings.new" "$desk_settings"
    printf '#!/usr/bin/env bash\n# @lamhix.title From The Desk\necho hello\n' >"${desk_settings%/*}/scripts/desk.sh"
    desk search "cmd"; sleep 1.5; desk hide
    { echo 'accent = "teal"'; sed 's/^sig = .*/sig = "From the laptop"\nmine = "only on the laptop"/' "$laptop_settings"; } >"$laptop_settings.new"; mv "$laptop_settings.new" "$laptop_settings"
    laptop search "connect another computer"; sleep 0.8; press Return; sleep 0.6
    capture "$out/features-computers.png" "$laptop_log"
    press Down Down Down Return Down Return Down Down Down Down Down Down Return; sleep 0.4
    capture "$out/features-alike.png" "$laptop_log"
    wait_for "$laptop_log" "from another computer: .*scripts/desk.sh" 8; sleep 1; press Escape; sleep 0.4; capture "$out/features-alike-row.png" "$laptop_log"; laptop hide
    grep -q "^mine = " "$desk_settings" && ! grep -q teal "$desk_settings" && grep -q "Best regards" "$laptop_settings" && ! grep -q "From the laptop" "$laptop_settings" \
        && result OK "the same settings" "the snippets are, the colour isn't" || result FAIL "the same settings" "compare $desk_settings and $laptop_settings"
    laptop search "from the desk"; sleep 1; laptop hide
    grep -q 'results for "from the desk": From The Desk' "$laptop_log" && result OK "the same scripts" "a script came over" || result FAIL "the same scripts" "see lamhix-laptop.log"
    grep -v "^mine = " "$laptop_settings" >"$laptop_settings.new"; mv "$laptop_settings.new" "$laptop_settings"; rm -f "${laptop_settings%/*}/scripts/desk.sh"
    laptop search "cmd"; sleep 2; laptop hide
    ! grep -q "^mine = " "$desk_settings" && [ ! -e "${desk_settings%/*}/scripts/desk.sh" ] && ls "${desk_settings%/*}"/backups/*/scripts/desk.sh >/dev/null 2>&1 \
        && result OK "removed on both" "and kept in backups" || result FAIL "removed on both" "Desk still has the snippet or the script, or no backup"
    laptop search "connect another computer"; sleep 0.8; press Return; sleep 0.6; press Delete Delete; sleep 2
    laptop hide
    left=$(ls "$data/lamhix-test/"clipboard-*.json "$data/lamhix-test2/"clipboard-*.json 2>/dev/null | wc -l | tr -d ' ')
    [ "$left" = 0 ] && result OK "disconnect" "its copies are gone from both" || result FAIL "disconnect" "$left lists are left"
else
    capture "$out/features-pairing.png" "$laptop_log"
    result FAIL "connect two computers" "code '$code'; see lamhix-desk.log and lamhix-laptop.log"
fi
pkill -f -- "$exe --hidden"; pkill -f -- "$second --hidden"
rm -rf "$root/target/second" "$root/target/laptop" "$root/target/backups"
[ -n "$copied_before" ] && copy "$copied_before"
[ $fails = 0 ]
