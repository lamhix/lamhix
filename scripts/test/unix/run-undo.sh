#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
log="$out/lamhix-undo.log"
copied_before=$(clipboard)
rm -f "$data/lamhix-test/clipboard.json" "$data/lamhix-test/frecency.json"
start_lamhix "$log"
open_with() { "$exe" hide; sleep 0.3; "$exe" search "$1"; sleep 0.8; }
rows() { grep -F "results for \"$1\": " "$log" | tail -1 | sed 's/.*": //'; }
undone() { grep -o "undone: .*" "$log" | tail -1; }
check() {
    [[ "$(rows "clip ")" == "$2" ]] && result OK "$1" "$(undone)" || result FAIL "$1" "it lists: $(rows "clip "); $(undone)"
}

open_with "undo "; [[ "$(rows "undo ")" == "Nothing to undo"* ]] && result OK "nothing yet" "" || result FAIL "nothing yet" "$(rows "undo ")"
copy "a first thing"; sleep 1.5; copy "a second thing"; sleep 1.5; copy "a third thing"; sleep 1.5
all="a third thing | a second thing | a first thing"
open_with "clip "
if [ "$(rows "clip ")" != "$all" ]; then
    result SKIP "copied things" "this desktop doesn't tell what is copied: $(rows "clip ")"
else
    press Down ctrl+k Up Return; sleep 0.6
    check "delete a clip" "a third thing | a first thing"
    capture "$out/undo-deleted.png" "$log"
    press ctrl+z; sleep 0.6; check "Ctrl+Z" "$all"
    open_with "clear clipboard"; press Return Return; sleep 0.8
    open_with "clip "; [[ "$(rows "clip ")" != *thing* ]] && result OK "clear them" "" || result FAIL "clear them" "$(rows "clip ")"
    open_with "undo last"; press Return; sleep 0.8
    open_with "clip "; check "undo last change" "$all"
fi
press Escape

snippet() { grep -q "^tst = " "$test_settings"; }
open_with ""; press ctrl+comma; sleep 1; type_text "add a snippet"; sleep 0.4; press Return; sleep 0.3; press Return; sleep 0.5
type_text tst; press Tab; type_text "Hello"; press Return; sleep 0.8
snippet && result OK "add a snippet" "" || result FAIL "add a snippet" "$(tail -1 "$log")"
press ctrl+z; sleep 0.6; capture "$out/undo-settings.png" "$log"
! snippet && [[ "$(undone)" == *"Added the snippet “tst”" ]] && result OK "in the settings" "$(undone)" || result FAIL "in the settings" "$(undone)"
"$exe" hide

open_with "timer 20m tea"; press Return; sleep 0.5
open_with "timer"; press Return; sleep 0.8
open_with "undo "; capture "$out/undo-list.png" "$log"
[[ "$(rows "undo ")" == "Cancelled the timer “tea”"* ]] && result OK "the list" "$(rows "undo ")" || result FAIL "the list" "$(rows "undo ")"
press Return; sleep 0.6
[[ "$(undone)" == *"timer “tea”" ]] && result OK "from the list" "$(undone)" || result FAIL "from the list" "$(undone)"

"$exe" hide; pkill -f -- "$exe --hidden"
copy "$copied_before"
[ $fails = 0 ]
