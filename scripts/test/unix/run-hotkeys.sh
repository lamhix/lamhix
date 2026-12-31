#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin hotkeys

open_with "stamp"; press ctrl+k Up Return; type_text "qq"; press Return; sleep 0.5
open_with "qq"
[[ "$(rows "qq")" == stamp* ]] && result OK "short name" "qq finds stamp first" || result FAIL "short name" "qq finds: $(rows "qq")"
open_with "clipboard history"; press ctrl+k Up Return; type_text "hh"; press Return; sleep 0.5
open_with ""; type_text "hh zz"; sleep 0.5; capture "$out/hotkeys-name.png" "$log"
grep -qF 'results for "clip zz": ' "$log" && result OK "and a space" "hh zz is clip zz" || result FAIL "and a space" "$(last "results for")"
"$exe" hide

if ! has_hotkeys; then result SKIP "hotkeys" "apps can't have them on this desktop"; finish; fi
before=$(count "first frame")
chord F11; sleep 1; chord F11; sleep 1; chord F11; sleep 1
opened=$(($(count "first frame") - before)); "$exe" hide; sleep 0.5
[ $opened = 2 ] && result OK "open, then close" "with its hotkey" \
    || result FAIL "open, then close" "three presses opened it $opened times, not two"
open_with "search files"; press ctrl+k Up Up Return; sleep 0.5; chord F9; sleep 0.8; capture "$out/hotkeys-set.png" "$log"; press Escape; "$exe" hide
grep -qE '^"mode:files" = ".*F9"' "$test_settings" && result OK "set a hotkey" "from the actions, saved at once" \
    || result FAIL "set a hotkey" "no mode:files in $test_settings"
chord F9; sleep 1
grep -q "hotkey for mode:files$" "$log" && result OK "use it" "it works with Lamhix closed" || result FAIL "use it" "no 'hotkey for mode:files' in the log"
open_setting "clipboard hotkey"; press Return; sleep 0.4; chord F10; sleep 0.5; capture "$out/hotkeys-settings.png" "$log"; press Return; sleep 0.5; "$exe" hide
grep -qE '^"mode:clipboard" = ".*F10"' "$test_settings" && result OK "set in the settings" "on the page of all hotkeys" \
    || result FAIL "set in the settings" "no mode:clipboard in $test_settings"
if [ -n "${PROBE:-}" ]; then
    open_with "hotkey probe"; press ctrl+k Up Up Return; sleep 0.5; chord F8; sleep 0.8; press Escape; "$exe" hide
    rm -f "$PROBE"; chord F8; sleep 2
    [ -f "$PROBE" ] && result OK "open an app" "with a hotkey of its own, Lamhix closed" || result FAIL "open an app" "$(last hotkey)"
fi
finish
