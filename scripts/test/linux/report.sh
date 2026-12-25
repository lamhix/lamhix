#!/usr/bin/env bash
# The table of run.sh, from the checks.txt in each folder of $1.
cd "$1" || exit 1
desktops="dwm i3 xfce sway hyprland kde gnome"
echo "# Lamhix on Linux"; echo
echo "How many checks passed. A dash is a pair that isn't in run.sh."; echo
printf '| |'; for d in $desktops; do printf ' %s |' "$d"; done; echo
printf '|---|'; for d in $desktops; do printf -- '---|'; done; echo
for name in $(ls -d */ | sed -nE 's#-(dwm|i3|xfce|sway|hyprland|kde|gnome)/$##p' | sort -u); do
    printf '| %s |' "$name"
    for d in $desktops; do
        if [ ! -f "$name-$d/checks.txt" ]; then printf ' – |'; continue; fi
        awk '{n[$1]++; if ($1 == "SKIP" && $2 == "desktop") none = 1}
            END {if (none) printf " not tried |"; else printf " %s %d of %d%s |", n["FAIL"] ? "❌" : "✅", n["OK"], n["OK"] + n["FAIL"], n["SKIP"] ? ", " n["SKIP"] " can'\''t be" : ""}' "$name-$d/checks.txt"
    done
    echo
done
echo; echo "## What failed or was skipped"; echo
grep -H -E "^(FAIL|SKIP|STOP)" */checks.txt | sed -E 's#^([^/]*)/checks.txt:#- \1: #' || echo "Nothing."
