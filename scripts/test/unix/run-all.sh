#!/usr/bin/env bash
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
source "$here/common.sh"
cd "$root"
one_run_at_a_time
report="$root/target/test-report.md"
steps=()
failed=0
all=false; [[ " $* " == *" --all "* ]] && all=true

step() {
    local name="$1"; shift
    local logfile="$out/step-${name// /-}.log"
    printf '▶ %s… ' "$name"
    if "$@" >"$logfile" 2>&1; then
        echo ok; steps+=("| $name | ✅ | |")
    else
        echo FAILED; failed=1
        local why; why=$(grep -m1 "^FAIL" "$logfile" || tail -1 "$logfile")
        steps+=("| $name | ❌ | \`${why//|//}\` (see ${logfile#$root/}) |")
    fi
}

echo "What this computer has:"
if ! bash "$here/check-tools.sh"; then
    echo "Install what is missing and run this again."
    exit 1
fi
echo

features=()
if $mac && ! xcrun -f metal >/dev/null 2>&1; then
    echo "No Metal compiler (Xcode): building with gpui_platform/runtime_shaders"
    features=(--features gpui_platform/runtime_shaders)
fi

step "format" cargo fmt --all --check
step "clippy" cargo clippy --workspace --all-targets ${features[@]+"${features[@]}"} -- -D warnings
step "core tests" cargo test -p lamhix-core
step "link tests" cargo test -p lamhix-link
step "extension tests" cargo test -p lamhix-js
step "release tests" cargo test -p release -p sign-release
step "app tests" cargo test -p lamhix ${features[@]+"${features[@]}"}
step "release build" cargo build --release -p lamhix ${features[@]+"${features[@]}"}
if [[ "${steps[$((${#steps[@]} - 1))]}" == *❌* ]]; then
    echo "The rest needs the release build. See target/test-shots/step-release-build.log"
    exit 1
fi
rm -rf "${out:?}/store"; rm -f "${out:?}/results.tsv" "${out:?}/"*.png "${out:?}/"step-part-*.log
command -v python3 >/dev/null && step "store extensions" python3 "$here/store.py" "$exe" "$out/store"
step "version" test "$("$exe" --version)" = "lamhix $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
$mac && step "disk image" bash "$here/check-disk-image.sh"
step "bench" env LAMHIX_INSTANCE=bench "$exe" bench "$out/bench.json"
if $all; then
    echo "Keys are pressed next. Hands off the keyboard after clicking into the text file."
    parts=$(cut -f1 "$root/scripts/test/parts.tsv")
else parts=visual; fi
for name in $parts; do
    [ ! -f "$here/run-$name.sh" ] || step "part $name" bash "$here/run-$name.sh"
done

if command -v ffmpeg >/dev/null; then
    mkdir -p "$out/sheet"; rm -f "$out/sheet/"*.png; i=0
    for id in $(cat "$root/scripts/test/cases.tsv" "$root/scripts/test/cases-store.tsv" | grep -v '^#' | cut -f1); do
        [ -f "$out/$id.png" ] || continue
        i=$((i + 1)); cp "$out/$id.png" "$out/sheet/$(printf %03d $i).png"
    done
    ffmpeg -loglevel error -y -i "$out/sheet/%03d.png" \
        -vf "scale=490:-1,tile=3x4:padding=6" "$out/sheet/page%d.png" || true
fi

{
    echo "# Lamhix test report"
    echo
    echo "- When: $(date '+%Y-%m-%d %H:%M')"
    echo "- Machine: $(uname -srm)${WAYLAND_DISPLAY:+ (Wayland)}${DISPLAY:+ (X11 $DISPLAY)}"
    echo "- Commit: $(git log -1 --format='%h %s')"
    echo
    echo "## Steps"
    echo
    echo "| Step | Result | Details |"
    echo "|---|---|---|"
    printf '%s\n' "${steps[@]}"
    if [ -f "$out/results.tsv" ]; then
        echo
        echo "## Cases"
        echo
        echo "OK and FAIL are checked automatically; LOOK means compare the screenshot with"
        echo "the expectation by eye (it depends on the machine)."
        echo
        echo "| Case | Result | Wanted | First results |"
        echo "|---|---|---|---|"
        tail -n +2 "$out/results.tsv" | while IFS=$'\t' read -r id status want got; do
            case "$status" in OK) mark=✅ ;; FAIL) mark=❌ ;; *) mark=👀 ;; esac
            echo "| [$id](test-shots/$id.png) | $mark $status | $want | ${got//|//} |"
        done
    fi
    while IFS=$'\t' read -r name title; do
        lines=$(grep -hE "^(OK|FAIL|LOOK|STOP|SKIP)" "$out/step-part-$name.log" 2>/dev/null)
        [ -z "$lines" ] || printf '\n## %s\n\n```\n%s\n```\n' "$title" "$lines"
    done <"$root/scripts/test/parts.tsv"
    if [ -s "$out/by-hand.tsv" ]; then
        echo; echo "## By hand"; echo
        echo "| Check | Result | Note |"; echo "|---|---|---|"
        while IFS=$'\t' read -r id status note; do
            case "$status" in OK) mark=✅ ;; FAIL) mark=❌ ;; *) mark=– ;; esac
            echo "| $id | $mark $status | ${note//|//} |"
        done <"$out/by-hand.tsv"
    fi
    if [ -f "$out/bench.json" ]; then
        echo; echo "## Speed"; echo; echo '```json'; cat "$out/bench.json"; echo; echo '```'
    fi
    echo
    echo "## Log"
    echo
    echo '```'
    grep -hE "apps from cache|scanned|icons in|bookmarks|indexed|exchange rates|first frame" \
        "$out/lamhix-start.log" 2>/dev/null | sed 's/^\[[^]]*\] //' | tail -12
    echo '```'
    echo
    echo "Screenshots: target/test-shots/"
    [ -d "$out/sheet" ] && echo "(all of them on target/test-shots/sheet/page*.png)."
} >"$report"

echo
echo "Report: ${report#$root/}"
if $all; then
    packed="target/lamhix-test-$(uname -s | tr '[:upper:]' '[:lower:]')-$(date +%Y%m%d-%H%M).tar.gz"
    tar czf "$packed" -C target test-report.md test-shots && echo "To send:  $packed (its pictures show your screen)"
fi
grep -c "❌" "$report" >/dev/null && grep "❌" "$report" | head -20
exit $failed
