#!/usr/bin/env bash
# Goes through scripts/test/by-hand.tsv with you: says what to do and what should happen,
# and writes down your answer for the report. You can stop and go on later; what you have
# answered is not asked again (--again starts over).
set -uo pipefail
source "$(dirname "$0")/common.sh"
answers="$out/by-hand.tsv"
[ "${1:-}" = --again ] && rm -f "$answers"
touch "$answers"
if [ "$(uname)" = Darwin ]; then here=mac key=Cmd; else here=linux key=Ctrl; fi

ask() { # $1 = question; sets $reply
    printf '%s ' "$1"
    # From the terminal: the list below is on the standard input.
    IFS= read -r reply </dev/tty || { echo; exit 0; }
}

install_build() {
    if [ $here = mac ]; then
        bash "$root/packaging/macos/build.sh" --install
    else
        local stage="$root/target/linux-app"
        rm -rf "$stage"; mkdir -p "$stage"
        cp "$exe" "$root/packaging/linux/lamhix.desktop" "$root/packaging/linux/install.sh" "$stage/"
        cp "$root/assets/lamhix-256.png" "$stage/lamhix.png"
        pkill -x lamhix 2>/dev/null; sleep 1
        # An update leaves start at login as it is.
        LAMHIX_UPDATING=1 sh "$stage/install.sh"
        (unset LAMHIX_INSTANCE; cd; nohup "${XDG_BIN_HOME:-$HOME/.local/bin}/lamhix" --hidden >/dev/null 2>&1 &)
    fi
}

echo "These use the Lamhix you have installed, not the test copy."
ask "Install this build as your Lamhix first? Your settings stay. [y/N]"
case "$reply" in [yY]*) install_build || exit 1 ;; esac

total=$(grep -v '^#' "$root/scripts/test/by-hand.tsv" | cut -f2 | grep -cE "^(all|$here)$")
number=0
while IFS=$'\t' read -r id where what then_; do
    [[ -z "$id" || "$id" == \#* ]] && continue
    [[ "$where" == all || "$where" == "$here" ]] || continue
    number=$((number + 1))
    cut -f1 "$answers" | grep -qx "$id" && continue
    printf '\n[%d/%d] %s\n   → %s\n' "$number" "$total" "${what//\{key\}/$key}" "${then_//\{key\}/$key}"
    while :; do
        ask "   Did it? y = yes, n = no, s = skip, q = stop here:"
        case "$reply" in
            y*) status=OK; break ;;
            n*) status=FAIL; break ;;
            s*) status=SKIP; break ;;
            q*) echo "Go on later with: bash scripts/test/unix/run-by-hand.sh"; exit 0 ;;
        esac
    done
    note=
    if [ $status = FAIL ] || [ "$id" = memory ]; then
        ask "   What did you see?"
        note="${reply//$'\t'/ }"
    fi
    printf '%s\t%s\t%s\n' "$id" "$status" "${note:--}" >>"$answers"
done <"$root/scripts/test/by-hand.tsv"
echo
echo "By hand: $(cut -f2 "$answers" | grep -c OK) fine, $(cut -f2 "$answers" | grep -c FAIL) not."
! cut -f2 "$answers" | grep -q FAIL
