#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin devices
copied_before=$(clipboard)
desk_log="$log"; laptop_log="$out/lamhix-laptop.log"
desk_settings="$test_settings"; laptop="$root/target/laptop"; laptop_settings="$laptop/settings.toml"
rm -rf "${root:?}/target/laptop" "${root:?}/target/backups" "${data:?}/lamhix-test2"
mkdir -p "$laptop"
set_setting "share_copies = true"
{ echo "share_copies = false"; sed 's/F11/F8/' "$root/scripts/test/settings.toml"; } >"$laptop_settings"
desk() { "$exe" "$@"; }
laptop() { LAMHIX_INSTANCE=test2 LAMHIX_SETTINGS="$laptop_settings" "$another" "$@"; }
start_another test2 "$laptop_log" LAMHIX_NAME=Laptop LAMHIX_SETTINGS="$laptop_settings"

desk search "connect another computer"; sleep 0.8; press Return Return; sleep 0.8
capture "$out/devices-code.png" "$desk_log"
code=$(grep -oE "code [0-9]{6} at" "$desk_log" | tail -1 | grep -oE "[0-9]{6}")
desk hide; laptop search "connect another computer"; sleep 0.8; press Return Down Return; sleep 0.5
type_text "$code 127.0.0.1"; press Return
if wait_log "$laptop_log" "paired with Desk" 10 && wait_log "$desk_log" "paired with Laptop" 5; then
    result OK "connect two computers" "with a code of six digits"
    laptop hide; copy "a text from the desk"
    wait_log "$laptop_log" "20 characters from Desk" 8 && result OK "a copied text arrives" "by itself" || copied FAIL "a copied text arrives" "see lamhix-devices.log and lamhix-laptop.log"
    laptop search "clip "; sleep 0.8; press Tab; sleep 0.6; capture "$out/devices-other.png" "$laptop_log"
    got=$(grep -o 'results for "clip ": .*' "$laptop_log" | tail -1)
    [[ "$got" == *"a text from the desk"* ]] && result OK "the other's list" "Tab in the clipboard history shows it" || copied FAIL "the other's list" "$got"
    laptop hide; copy "a text from here"; sleep 2
    laptop search "clip "; sleep 0.8; press Tab; sleep 0.6; press Down ctrl+k Down Return; sleep 1.5
    laptop search "clip "; sleep 0.8; capture "$out/devices-taken.png" "$laptop_log"; laptop hide
    got=$(grep -o 'results for "clip ": .*' "$laptop_log" | tail -1)
    [ "$(clipboard)" = "a text from the desk" ] && [[ "$got" == *': a text from the desk | a text from here'* ]] \
        && result OK "take it from there" "it is the last copy here too" || copied FAIL "take it from there" "the clipboard has: $(clipboard); $got"
    if $mac; then
        note="$out/a note.txt"; echo "from the desk" >"$note"
        for _ in 1 2; do
            laptop hide; copy_file "$note"; sleep 2
            laptop search "clip "; sleep 0.8; press Tab; sleep 0.6; press ctrl+k Down Return; sleep 2.5
        done
        got=$(osascript -e "POSIX path of (the clipboard as «class furl»)" 2>&1)
        [[ "$got" == */received/* ]] && cmp -s "$got" "$note" && result OK "a copied file" "it came over" || result FAIL "a copied file" "the clipboard has: $got"
        [ "$(grep -c "it is here already" "$laptop_log")" = 1 ] && result OK "the same file again" "it isn't sent twice" || result FAIL "the same file again" "see lamhix-laptop.log"
    fi
    laptop hide
    set_setting 'keep_alike = ["snippets", "scripts"]'
    printf '#!/usr/bin/env bash\n# @lamhix.title From The Desk\necho hello\n' >"$root/target/scripts/desk.sh"
    desk search "cmd"; sleep 1.5; desk hide
    { echo 'accent = "teal"'; sed 's/^sig = .*/sig = "From the laptop"\nmine = "only on the laptop"/' "$laptop_settings"; } >"$laptop_settings.new"; mv "$laptop_settings.new" "$laptop_settings"
    laptop search "connect another computer"; sleep 0.8; press Return; sleep 0.6
    capture "$out/devices-computers.png" "$laptop_log"
    type_text "share my settings"; sleep 0.4; press Return; sleep 0.4; press Return Down Return Down Down Down Down Down Down Return; sleep 0.4
    capture "$out/devices-alike.png" "$laptop_log"
    wait_log "$laptop_log" "from another computer: .*scripts/desk.sh" 8; sleep 1; laptop hide
    grep -q "^mine = " "$desk_settings" && ! grep -q teal "$desk_settings" && grep -q "Best regards" "$laptop_settings" && ! grep -q "From the laptop" "$laptop_settings" \
        && result OK "the same settings" "the snippets are, the colour isn't" || result FAIL "the same settings" "compare $desk_settings and $laptop_settings"
    laptop search "from the desk"; sleep 1; laptop hide
    grep -q 'results for "from the desk": From The Desk' "$laptop_log" && result OK "the same scripts" "a script came over" || result FAIL "the same scripts" "see lamhix-laptop.log"
    grep -v "^mine = " "$laptop_settings" >"$laptop_settings.new"; mv "$laptop_settings.new" "$laptop_settings"; rm -f "$laptop/scripts/desk.sh"
    laptop search "cmd"; sleep 2; laptop hide
    ! grep -q "^mine = " "$desk_settings" && [ ! -e "$root/target/scripts/desk.sh" ] && ls "$root/target/backups"/*/scripts/desk.sh >/dev/null 2>&1 \
        && result OK "removed on both" "and kept in backups" || result FAIL "removed on both" "Desk still has the snippet or the script, or no backup"
    laptop search "connect another computer"; sleep 0.8; press Return; sleep 0.6; press Delete Delete; sleep 2
    laptop hide
    left=$(ls "$kept/"clipboard-*.json "$data/lamhix-test2/"clipboard-*.json 2>/dev/null | wc -l | tr -d ' ')
    [ "$left" = 0 ] && result OK "disconnect" "its copies are gone from both" || result FAIL "disconnect" "$left lists are left"
else
    capture "$out/devices-pairing.png" "$laptop_log"
    result FAIL "connect two computers" "code '$code'; see lamhix-devices.log and lamhix-laptop.log"
fi
stop "$another"
[ -z "$copied_before" ] || copy "$copied_before"
finish
