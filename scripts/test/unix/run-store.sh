#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin store
notes="$root/target/extensions/notes"
open_with "store notes"; press Return; sleep 1
[ -f "$notes/icon.svg" ] && result OK "install" "Notes is in the extensions folder" || result FAIL "install" "no $notes/icon.svg"
open_with "note from the test"; press Return; sleep 1; capture "$out/store-note.png" "$log"
grep -q "from the test" "$notes/storage.json" 2>/dev/null && result OK "use" "a note was written down" \
    || result FAIL "use" "the note is not in $notes/storage.json"
open_with "store notes"; press ctrl+k Down Return; sleep 1
if [ ! -f "$notes/extension.toml" ] && [ -f "$notes/storage.json" ]; then result OK "remove" "it is gone and what it saved stayed"
else result FAIL "remove" "see what is left in $notes"; fi
"$exe" hide; "$exe" "lamhix://store/weather"
if wait_for_results "store weather" 5 && [ ! -d "$root/target/extensions/weather" ]; then
    result OK "link" "it shows Weather and installs nothing"
else result FAIL "link" "no search for 'store weather' in the log, or it was installed"; fi
finish
