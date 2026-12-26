#!/usr/bin/env bash
# Types every query in scripts/test/cases.tsv into Lamhix and saves a screenshot of each,
# then those of cases-store.tsv with the extensions of the store installed (store.py).
# Usage (from the repository root, after cargo build --release -p lamhix):
#   bash scripts/test/unix/run-visual.sh
# Output: target/test-shots/<id>.png, expectations.txt, results.tsv (the automatic checks)
# and lamhix.log. Runs its own copy beside yours. Exit code 1 if a check failed.
# macOS: allow Screen Recording for your terminal. Linux X11: maim or imagemagick.
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
log="$out/lamhix.log"
start_lamhix "$log"
: >"$out/expectations.txt"
printf 'id\tstatus\twant\tgot\n' >"$out/results.tsv"
failed=0
checked=0
run_cases() { # $1 = the cases, $2 = seconds to wait for results
    while IFS= read -r line; do
        # A copy made on Windows may end its lines as Windows does.
        line="${line%$'\r'}"
        [[ -z "$line" || "$line" == \#* ]] && continue
        # Split on tabs by hand: `read` with IFS=$'\t' merges two tabs in a row, which
        # shifts every field of a case with an empty query ("empty").
        id="${line%%$'\t'*}"; line="${line#*$'\t'}"
        # Linux has no workspaces yet.
        [[ "$(uname)" != Darwin && "$id" == workspace* ]] && continue
        query="${line%%$'\t'*}"; line="${line#*$'\t'}"
        want="${line%%$'\t'*}"; check=""
        [[ "$line" == *$'\t'* ]] && check="${line#*$'\t'}"
        "$exe" search "$query"
        sleep 0.7
        [ "$2" = 0 ] || { wait_for_results "$log" "$query" "$2"; sleep 0.3; }
        capture "$out/$id.png" "$log"
        # The first titles, from the debug line Lamhix logs for this exact query.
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
        # "-" for no check: the report reads this with IFS=$'\t', which merges empty fields.
        printf '%s\t%s\t%s\t%s\n' "$id" "$status" "${check:--}" "$got" >>"$out/results.tsv"
        "$exe" hide
        sleep 0.2
        printf '%-18s %s\n' "$id" "$want" >>"$out/expectations.txt"
    done <"$1"
}
run_cases "$root/scripts/test/cases.tsv" 0
if [ -d "$out/store" ]; then
    # On its own log, or the results of the first run could be taken for these.
    first_log="$log"; log="$out/lamhix-store.log"
    start_lamhix "$log" "$out/store"
    run_cases "$root/scripts/test/cases-store.tsv" 10
    log="$first_log"
fi
echo "Checks: $((checked - failed)) of $checked passed. Screenshots in $out; compare each with expectations.txt."
grep -E "apps from cache|scanned|bookmarks|indexed|exchange rates|first frame" "$log" | tail -12
pkill -f -- "$exe --hidden" 2>/dev/null || true
[ "$failed" -eq 0 ]
