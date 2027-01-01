#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin settings

open_with ""; press ctrl+comma; sleep 1; capture "$out/settings-1.png" "$log"
for page in 2 3 4 5 6 7 8 9 10; do press Tab; sleep 0.4; capture "$out/settings-$page.png" "$log"; done
result LOOK "every page" "settings-1.png to settings-10.png"

open_with ""; press ctrl+comma; sleep 0.8; type_text "night mode"; sleep 0.5
capture "$out/settings-find.png" "$log"; press Return; sleep 0.5
if grep -q 'found "Theme" in Appearance' "$log"; then
    press Return; sleep 0.3; press Down Return; sleep 0.5
    grep -q '^theme = "dark"' "$test_settings" \
        && result OK "find a setting" "\"night mode\" went to the theme, and Enter changed it" \
        || result FAIL "find a setting" "the theme wasn't changed there"
else result FAIL "find a setting" "$(last "settings found")"; fi

left() { last "window at" | awk '{print int($(NF - 5))}'; }
top() { last "window at" | awk '{print int($(NF - 4))}'; }
if $wayland && [[ "${XDG_CURRENT_DESKTOP:-}" == *GNOME* ]]; then
    result SKIP "place" "this desktop places every window itself"
else
    open_with ""; usual=$(top); usual_left=$(left)
    open_setting "place on the screen"; press Return; press $(printf 'Up %.0s' $(seq 21)); capture "$out/settings-place.png" "$log"
    press Return; sleep 0.6
    open_with ""; at=$(top)
    if grep -q '^open_at = 100' "$test_settings" && { $wayland || [ "$at" -lt "$usual" ]; }; then
        result OK "place, at the top" "from $usual to $at"
    else result FAIL "place, at the top" "from $usual to $at; $(grep open_at "$test_settings")"; fi
    if ! $wayland; then
        from="$(left) $(top)"; read -r x y <<<"$from"
        open_setting "place on the screen"; press Return; sleep 0.4
        mouse_in_lamhix "$log" 200 40 120 90; press Return; sleep 0.6
        open_with ""; capture "$out/settings-dragged.png" "$log"; to="$(left) $(top)"
        if awk -v to="$to" -v x="$((x - 80))" -v y="$((y + 50))" 'BEGIN { split(to, at, " "); a = at[1] - x; b = at[2] - y; exit !(a * a <= 9 && b * b <= 9) }'; then
            result OK "place, with the mouse" "from $from to $to"
        else result FAIL "place, with the mouse" "from $from to $to; $(grep open_ "$test_settings")"; fi
    fi
    open_setting "place on the screen"; press BackSpace; sleep 0.6
    open_with ""; at=$(top)
    if ! grep -q '^open_a' "$test_settings" && [ "$at" = "$usual" ]; then result OK "place, the usual" "back to $at"
    else result FAIL "place, the usual" "at $at, not $usual; $(grep open_at "$test_settings")"; fi
    if ! $wayland; then
        open_setting "place on the screen"; press Return; sleep 0.4; capture "$out/settings-lines.png" "$log"
        mouse_in_lamhix "$log" 200 100 222 60; press Return; sleep 0.6
        open_with ""; to="$(left) $(top)"
        if [ "${to% *}" = "$usual_left" ] && [ "${to#* }" != "$usual" ]; then
            result OK "the centre line holds" "from $usual_left $usual to $to"
        else result FAIL "the centre line holds" "from $usual_left $usual to $to"; fi
        open_setting "place on the screen"; press BackSpace; sleep 0.6
        open_setting "place on the screen"; press Return; sleep 0.4
        mouse_in_lamhix "$log" 717 200 757 200; capture "$out/settings-larger.png" "$log"; press Return; sleep 0.6
        open_with ""; capture "$out/larger.png" "$log"; to="$(left) $(top)"; wide=$(last "window at" | awk '{print int($(NF - 3))}')
        if [ "$wide" = 800 ] && [ "$to" = "$((usual_left - 40)) $usual" ]; then
            result OK "larger by an edge" "$wide wide, and still in the middle"
        else result FAIL "larger by an edge" "$wide wide, from $usual_left $usual to $to"; fi
        open_setting "place on the screen"; press BackSpace; sleep 0.6
    fi
fi
finish
