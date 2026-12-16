#!/usr/bin/env bash
# Types every query in scripts/test/cases.tsv into Lamhix and saves a screenshot of each.
# Usage (from the repository root, after cargo build --release -p lamhix):
#   bash scripts/test/unix/run-visual.sh
# Output: target/test-shots/<id>.png, expectations.txt and lamhix.log. Stops a running Lamhix.
# macOS: allow Screen Recording for your terminal. Linux X11: maim or imagemagick.
set -uo pipefail
source "$(dirname "$0")/common.sh"
log="$out/lamhix.log"
start_lamhix "$log"
: >"$out/expectations.txt"
while IFS=$'\t' read -r id query want; do
    [[ -z "$id" || "$id" == \#* ]] && continue
    "$exe" search "$query"
    sleep 0.7
    capture "$out/$id.png" "$log"
    "$exe" hide
    sleep 0.2
    printf '%-18s %s\n' "$id" "$want" >>"$out/expectations.txt"
done <"$root/scripts/test/cases.tsv"
echo "Screenshots in $out; compare each with expectations.txt."
grep -E "apps from cache|scanned|bookmarks|indexed|exchange rates|first frame" "$log" | tail -12
