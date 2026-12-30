#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
log="$out/lamhix.log"
start_lamhix "$log"
: >"$out/expectations.txt"
printf 'id\tstatus\twant\tgot\n' >"$out/results.tsv"
failed=0
checked=0
run_cases() {
    while IFS= read -r line; do
        line="${line%$'\r'}"
        [[ -z "$line" || "$line" == \#* ]] && continue
        id="${line%%$'\t'*}"; line="${line#*$'\t'}"
        [[ "$(uname)" != Darwin && "$id" == workspace* ]] && continue
        query="${line%%$'\t'*}"; line="${line#*$'\t'}"
        want="${line%%$'\t'*}"; check=""
        [[ "$line" == *$'\t'* ]] && check="${line#*$'\t'}"
        "$exe" search "$query"
        sleep 0.7
        [ "$2" = 0 ] || { wait_for_results "$log" "$query" "$2"; sleep 0.3; }
        capture "$out/$id.png" "$log"
        marker="results for \"$query\": "
        got=$(grep -F -- "$marker" "$log" | tail -1)
        got="${got#*"$marker"}"
        first="${got%% | *}"
        if [ -z "$check" ]; then
            status=LOOK
        else
            checked=$((checked + 1))
            if printf '%s' "$first" | grep -qiF -- "$check"; then status=OK; else
                status=FAIL; failed=$((failed + 1))
                printf 'FAIL %-18s wanted %s, first result %s\n' "$id" "'$check'" "'$first'"
            fi
        fi
        printf '%s\t%s\t%s\t%s\n' "$id" "$status" "${check:--}" "$got" >>"$out/results.tsv"
        "$exe" hide
        sleep 0.2
        printf '%-18s %s\n' "$id" "$want" >>"$out/expectations.txt"
    done <"$1"
}
run_cases "$root/scripts/test/cases.tsv" 0
if [ -d "$out/store" ]; then
    first_log="$log"; log="$out/lamhix-store.log"
    start_lamhix "$log" "$out/store"
    run_cases "$root/scripts/test/cases-store.tsv" 10
    log="$first_log"
fi
echo "Checks: $((checked - failed)) of $checked passed. Screenshots in $out; compare each with expectations.txt."
grep -E "apps from cache|scanned|bookmarks|indexed|exchange rates|first frame" "$log" | tail -12
pkill -f -- "$exe --hidden" 2>/dev/null || true
[ "$failed" -eq 0 ]
