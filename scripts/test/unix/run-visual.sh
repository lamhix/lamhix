#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin visual
: >"$out/expectations.txt"
printf 'id\tstatus\twant\tgot\n' >"$out/results.tsv"
checked=0
run_cases() {
    local line id query want check got first status i
    while IFS= read -r line; do
        line="${line%$'\r'}"
        [[ -z "$line" || "$line" == \#* ]] && continue
        id="${line%%$'\t'*}"; line="${line#*$'\t'}"
        ! $mac && [[ "$id" == workspace* ]] && continue
        query="${line%%$'\t'*}"; line="${line#*$'\t'}"
        want="${line%%$'\t'*}"; check=""
        [[ "$line" == *$'\t'* ]] && check="${line#*$'\t'}"
        "$exe" search "$query"
        for ((i = 0; i < $2 * 5; i++)); do
            sleep 0.2; got=$(rows "$query"); first="${got%% | *}"
            [ -n "$got" ] && printf '%s' "$first" | grep -qiF -- "$check" && break
        done
        sleep 0.3; capture "$out/$id.png" "$log"
        status=LOOK
        if [ -n "$check" ]; then
            checked=$((checked + 1)); status=OK
            printf '%s' "$first" | grep -qiF -- "$check" \
                || { status=FAIL; result FAIL "$id" "wanted '$check', first result '$first'"; }
        fi
        printf '%s\t%s\t%s\t%s\n' "$id" "$status" "${check:--}" "$got" >>"$out/results.tsv"
        printf '%-18s %s\n' "$id" "$want" >>"$out/expectations.txt"
    done <"$1"
}
window="$out/a window.txt"; echo "a window" >"$window"
! $mac || { edit_text "$window"; sleep 3; }
run_cases "$root/scripts/test/cases.tsv" 3
close_text "a window.txt"
if [ -d "$out/store" ]; then
    "$exe" hide; cp -R "$out/store/." "$root/target/extensions/"
    run_cases "$root/scripts/test/cases-store.tsv" 10
fi
echo "Checks: $((checked - fails)) of $checked passed. Screenshots in $out; compare each with expectations.txt."
finish
