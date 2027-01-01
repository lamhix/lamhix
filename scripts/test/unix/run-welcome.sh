#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin welcome

if $mac; then (
    app="$root/target/again/Lamhix.app"; mkdir -p "$app/Contents/MacOS"
    cp "$exe" "$app/Contents/MacOS/lamhix"
    sed "s/VERSION/0.0.0/g" "$root/packaging/macos/Info.plist" >"$app/Contents/Info.plist"
    codesign --force --sign - "$app" 2>/dev/null
    to="$out/lamhix-again.log"; : >"$to"
    again() { open --env LAMHIX_INSTANCE=again --env LAMHIX_SETTINGS="$test_settings" --stderr "$to" "$app" "$@"; }
    again --args --hidden; sleep 5
    again; sleep 2; first=$(shown); beside "$to"; second=$(shown)
    again; sleep 2; third=$(shown); beside "$to"; fourth=$(shown)
    pkill -f "$app/Contents/MacOS/lamhix"
    echo "$first $second $third $fourth" >"$out/again.txt"
    [ "$first $second $third $fourth" = "true false true false" ]
) && result OK "opened from Finder" "and hidden by a click beside it, twice" \
  || result FAIL "opened from Finder" "shown and hidden: $(cat "$out/again.txt")"
fi

seen="$data/lamhix-test-welcome"; tour="$out/lamhix-tour.log"; news="$out/lamhix-news.log"
own="$out/welcome-settings.toml"; sed "s/F11/F9/" "$test_settings" >"$own"
on_other() { LAMHIX_INSTANCE=test-welcome LAMHIX_SETTINGS="$own" "$another" "$@"; }
mkdir -p "$seen"; echo '{}' >"$seen/welcome.json"; "$exe" hide
start_another test-welcome "$tour" LAMHIX_SETTINGS="$own" LAMHIX_WELCOME=1
hidden=yes
if $mac; then
    answers=; for one in control screen files apps nothing; do "$exe" allowed $one; answers+=$?; done
    [[ $answers =~ ^[01]{4}2$ ]] && result OK "ask for the permissions" "a new start of Lamhix answers for each" \
        || result FAIL "ask for the permissions" "the answers were $answers"
fi
if $mac; then
    capture "$out/welcome-permissions.png" "$tour"
    beside "$tour"; [ "$(shown)" = false ] || hidden=no
fi
on_other hide; sleep 0.5; on_other show; sleep 1; capture "$out/welcome-1.png" "$tour"
for page in 2 3 4 5 6 7 8 9; do
    press Return; sleep 0.6
    grep -q "welcome tour done" "$tour" && break
    capture "$out/welcome-$page.png" "$tour"
done
on_other hide; stop "$another"
grep -q "welcome tour done" "$tour" && [ $hidden = yes ] && result OK "welcome tour" "Enter goes through all of it" \
    || result FAIL "welcome tour" "no 'welcome tour done' in lamhix-tour.log, or on macOS a click beside it didn't hide it"
if ! has_hotkeys; then result SKIP "ready hotkeys" "apps can't have them on this desktop"
elif grep -q '^"mode:clipboard" = ' "$own"; then
    result OK "ready hotkeys" "$(grep -E '^("mode:clipboard"|"cmd:|mouse_keys)' "$own" | paste -sd ' ' -)"
else result FAIL "ready hotkeys" "$(grep "no ready hotkey" "$tour" | paste -sd ' ' -)"; fi

if command -v python3 >/dev/null; then
    python3 "$root/scripts/test/release.py" 18767 & release=$!; disown
    wait_port 18767
    echo '{"tour": true, "version": "0.1.0"}' >"$seen/welcome.json"
    start_another test-welcome "$news" LAMHIX_SETTINGS="$own" LAMHIX_WELCOME=1 LAMHIX_UPDATE_API=http://127.0.0.1:18767
    on_other show; sleep 1; capture "$out/welcome-news.png" "$news"
    press Return; sleep 0.6; on_other search "check for updates"; sleep 1; press Return; sleep 1.5
    capture "$out/update.png" "$news"; on_other hide; stop "$another"; kill $release
    grep -q "what's new in .*: [1-9][0-9]* notes" "$news" && grep -q "what's new in .* read" "$news" && ! grep -q '"0.1.0"' "$seen/welcome.json" \
        && result OK "what's new" "after an update, once" || result FAIL "what's new" "see welcome-news.png and lamhix-news.log"
    [ "$(grep -c "update: 99.0.0 is out" "$news")" -ge 2 ] && grep -q "updates opened" "$news" \
        && result OK "updates" "found at the start, and again when asked: update.png" \
        || result FAIL "updates" "see update.png and lamhix-news.log"
fi
finish
