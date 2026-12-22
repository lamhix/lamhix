#!/usr/bin/env bash
# Every check in one go, for macOS and Linux. Run from the repository root:
#   bash scripts/test/unix/run-all.sh              # static checks, build, all visual cases
#   bash scripts/test/unix/run-all.sh --interactive # also the key-press checks (see below)
# Writes target/test-report.md: what passed, what failed, the log numbers and where the
# screenshots are. Exit code 1 if anything failed.
#
# --interactive pastes into a text editor you open first (see run-interactive.sh), so keep
# your hands off the keyboard while it runs. macOS: allow Screen Recording (and, with
# --interactive, Accessibility) for the terminal. Linux: maim or imagemagick; xdotool/wtype.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
source "$here/common.sh"
cd "$root"
report="$root/target/test-report.md"
steps=()
failed=0

step() { # $1 = name, rest = command
    local name="$1"; shift
    local logfile="$out/step-${name// /-}.log"
    printf '▶ %s… ' "$name"
    if "$@" >"$logfile" 2>&1; then
        echo ok; steps+=("| $name | ✅ | |")
    else
        echo FAILED; failed=1
        steps+=("| $name | ❌ | \`$(tail -1 "$logfile" | tr '|' '/')\` (see ${logfile#$root/}) |")
    fi
}

features=()
# GPUI compiles its Metal shaders with Xcode's `metal` tool. Without Xcode (or with its
# licence not yet accepted) build them at run time instead; the window looks the same.
if [ "$(uname)" = Darwin ] && ! xcrun -f metal >/dev/null 2>&1; then
    echo "No Metal compiler (Xcode): building with gpui_platform/runtime_shaders"
    features=(--features gpui_platform/runtime_shaders)
fi

step "format" cargo fmt --all --check
step "clippy" cargo clippy --workspace --all-targets ${features[@]+"${features[@]}"} -- -D warnings
step "core tests" cargo test -p lamhix-core
step "link tests" cargo test -p lamhix-link
step "app tests" cargo test -p lamhix ${features[@]+"${features[@]}"}
step "release build" cargo build --release -p lamhix ${features[@]+"${features[@]}"}
step "visual cases" bash "$here/run-visual.sh"
if [[ " $* " == *" --interactive "* ]]; then
    step "key-press checks" bash "$here/run-interactive.sh"
fi

# Contact sheets of the screenshots, if ffmpeg is there.
if command -v ffmpeg >/dev/null; then
    mkdir -p "$out/sheet"; rm -f "$out/sheet/"*.png; i=0
    for id in $(grep -v '^#' "$root/scripts/test/cases.tsv" | cut -f1); do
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
    echo
    echo "## Log"
    echo
    echo '```'
    grep -hE "apps from cache|scanned|icons in|bookmarks|indexed|exchange rates|first frame" \
        "$out/lamhix.log" 2>/dev/null | sed 's/^\[[^]]*\] //' | tail -12
    echo '```'
    echo
    echo "Compare with the Windows numbers in docs/test-runbook.md. Screenshots: target/test-shots/"
    [ -d "$out/sheet" ] && echo "(all of them on target/test-shots/sheet/page*.png)."
} >"$report"

echo
echo "Report: ${report#$root/}"
grep -c "❌" "$report" >/dev/null && grep "❌" "$report" | head -20
exit $failed
