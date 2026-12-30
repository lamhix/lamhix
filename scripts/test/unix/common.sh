root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
exe="${LAMHIX:-${CARGO_TARGET_DIR:-$root/target}/release/lamhix}"
out="${OUT:-$root/target/test-shots}"
mkdir -p "$out"

export LAMHIX_INSTANCE=test
if [ "$(uname)" = Darwin ]; then data="$HOME/Library/Application Support"; else data="${XDG_DATA_HOME:-$HOME/.local/share}"; fi

one_run_at_a_time() {
    [ -z "${LAMHIX_TEST_RUN:-}" ] || return 0
    local lock="$root/target/test-run.pid" other
    other=$(cat "$lock" 2>/dev/null)
    if [ -n "$other" ] && kill -0 "$other" 2>/dev/null; then
        echo "Another run of the tests is still going (process $other). Wait for it, or stop it"
        echo "with Ctrl+C in its terminal, and run this again."
        exit 1
    fi
    echo $$ >"$lock"
    export LAMHIX_TEST_RUN=$$
    trap 'rm -f "$root/target/test-run.pid"' EXIT
}
start_lamhix() {
    pkill -f -- "$exe --hidden" 2>/dev/null || true
    sleep 1
    test_settings="$root/target/test-settings.toml"
    cp "$root/scripts/test/settings.toml" "$test_settings"
    rm -rf "$root/target/scripts"; mkdir -p "$root/target/scripts"
    cp "$root/scripts/test/scripts/"*.sh "$root/target/scripts/"
    rm -rf "$root/target/extensions"; mkdir -p "$root/target/extensions/hello"
    cp "$root/crates/lamhix-core/src/plugins/hello/"* "$root/target/extensions/hello/"
    [ -z "${2:-}" ] || cp -R "$2/." "$root/target/extensions/"
    LAMHIX_SETTINGS="$test_settings" RUST_LOG=lamhix=debug,lamhix_core=info \
        "$exe" --hidden 2>"$1" &
    sleep 6
}

capture() {
    local line x y w h s
    line=$(grep -o 'window at .*' "$2" | tail -1)
    read -r _ _ x y w h _ s <<<"$line"
    [ -n "${s:-}" ] || { echo "no picture for $1: the log doesn't say where the window is" >&2; return 1; }
    if [ "$(uname)" = Darwin ]; then
        screencapture -x -R"${x%.*},${y%.*},${w%.*},${h%.*}" "$1"
        return
    fi
    local px py pw ph
    px=$(awk "BEGIN{print int($x*$s)}"); py=$(awk "BEGIN{print int($y*$s)}")
    pw=$(awk "BEGIN{print int($w*$s)}"); ph=$(awk "BEGIN{print int($h*$s)}")
    if [ -n "${WAYLAND_DISPLAY:-}" ]; then
        if command -v grim >/dev/null; then grim "$1"
        elif command -v gnome-screenshot >/dev/null; then gnome-screenshot -f "$1"
        else echo "install grim (wlroots) or gnome-screenshot" >&2; fi
    elif command -v maim >/dev/null; then maim -g "${pw}x${ph}+${px}+${py}" "$1"
    elif command -v import >/dev/null; then import -window root -crop "${pw}x${ph}+${px}+${py}" "$1"
    else echo "install maim or imagemagick for screenshots" >&2; fi
}

fails=0
result() {
    [ "$1" = FAIL ] && fails=$((fails + 1))
    printf '%-5s %-22s %s\n' "$1" "$2" "$3"
}

clipboard() {
    if [ "$(uname)" = Darwin ]; then pbpaste
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then wl-paste -n 2>/dev/null
    elif command -v xclip >/dev/null; then xclip -o -selection clipboard 2>/dev/null
    else xsel -ob 2>/dev/null; fi
}
copy() {
    if [ "$(uname)" = Darwin ]; then printf %s "$1" | pbcopy
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then printf %s "$1" | wl-copy --type 'text/plain;charset=utf-8'
    elif command -v xclip >/dev/null; then printf %s "$1" | xclip -selection clipboard >/dev/null 2>&1
    else printf %s "$1" | xsel -ib >/dev/null 2>&1; fi
}
copy_picture() {
    if [ "$(uname)" = Darwin ]; then osascript -e "set the clipboard to (read (POSIX file \"$1\") as «class PNGf»)"
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then wl-copy --type image/png <"$1"
    else xclip -selection clipboard -t image/png -i "$1" >/dev/null 2>&1; fi
}

shown() {
    if [ "$(uname)" = Darwin ]; then
        osascript -l JavaScript -e 'ObjC.import("CoreGraphics");
            const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(
                $.kCGWindowListOptionOnScreenOnly | $.kCGWindowListExcludeDesktopElements, 0)));
            all.some(w => /^lamhix$/i.test(w.kCGWindowOwnerName) && w.kCGWindowLayer > 0)'
    elif [ -n "$(xdotool search --onlyvisible --class lamhix 2>/dev/null)" ]; then echo true
    else echo false; fi
}
chord() {
    if [ "$(uname)" = Darwin ]; then
        local code; case "$1" in F7) code=98 ;; F8) code=100 ;; F9) code=101 ;; F10) code=109 ;; F11) code=103 ;; esac
        osascript -e "tell application \"System Events\" to key code $code using {control down, option down, shift down}"
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
        wtype -M ctrl -M alt -M shift -k "$1" -m shift -m alt -m ctrl
    else
        xdotool key "ctrl+alt+shift+$1"
    fi
}

click() {
    local mac=Left button=0 x11=1; [ "${3:-}" != right ] || { mac=Right; button=1; x11=3; }
    if [ "$(uname)" = Darwin ]; then
        osascript -l JavaScript -e "ObjC.import('CoreGraphics');
            for (const kind of [\$.kCGEventMouseMoved, \$.kCGEvent${mac}MouseDown, \$.kCGEvent${mac}MouseUp]) {
                \$.CGEventPost(\$.kCGHIDEventTap, \$.CGEventCreateMouseEvent(null, kind, {x: $1, y: $2}, $button));
                delay(0.08);
            }" >/dev/null
    else
        local s; s=$(grep -o 'window at .*' "$log" | tail -1 | sed 's/.* scale //')
        xdotool mousemove "$(awk "BEGIN{print int($1 * ${s:-1})}")" "$(awk "BEGIN{print int($2 * ${s:-1})}")" sleep 0.1 click $x11
    fi
}

mouse_in_lamhix() {
    local x y w h s times=1
    read -r _ _ x y w h _ s <<<"$(grep -o 'window at .*' "$1" | tail -1)"
    [ "$(uname)" != Darwin ] || s=1
    at() { awk "BEGIN{print int(($1 + $2) * $s)}"; }
    local x1 y1 x2 y2; x1=$(at "$x" "$2"); y1=$(at "$y" "$3")
    if [ $# = 5 ]; then x2=$(at "$x" "$4"); y2=$(at "$y" "$5"); else x2=$x1; y2=$y1; times=$4; fi
    if [ "$(uname)" = Darwin ]; then
        osascript -l JavaScript -e "ObjC.import('CoreGraphics');
            const send = (kind, x, y, clicks) => {
                const event = \$.CGEventCreateMouseEvent(null, kind, {x: x, y: y}, 0);
                \$.CGEventSetIntegerValueField(event, 1, clicks);
                \$.CGEventPost(\$.kCGHIDEventTap, event); delay(0.05);
            };
            send(\$.kCGEventMouseMoved, $x1, $y1, 0);
            for (let click = 1; click <= $times; click++) {
                send(\$.kCGEventLeftMouseDown, $x1, $y1, click);
                if ($x1 != $x2 || $y1 != $y2) for (const part of [0.3, 0.6, 1])
                    send(\$.kCGEventLeftMouseDragged, $x1 + ($x2 - $x1) * part, $y1 + ($y2 - $y1) * part, click);
                send(\$.kCGEventLeftMouseUp, $x2, $y2, click);
            }" >/dev/null
    elif [ $# = 5 ]; then
        xdotool mousemove "$x1" "$y1" sleep 0.1 mousedown 1 sleep 0.1 mousemove "$(((x1 + x2) / 2))" "$(((y1 + y2) / 2))" \
            sleep 0.1 mousemove "$x2" "$y2" sleep 0.1 mouseup 1
    else xdotool mousemove "$x1" "$y1" sleep 0.1 click --repeat "$times" --delay 60 1; fi
    sleep 0.3
}

lamhix_in_front() {
    [ "$(uname)" = Darwin ] || return 0
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
        [ "$(shown)" = true ] && return 0
        sleep 0.2
    done
    echo "STOP: the test copy's window is not on screen; no keys were pressed (line ${BASH_LINENO[1]})" >&2
    pkill -f -- "$exe --hidden" 2>/dev/null
    exit 1
}

press() {
    if [ "$(uname)" = Darwin ]; then
        lamhix_in_front
        local script='tell application "System Events"'
        for key in "$@"; do
            case "$key" in
                Return) script+=$'\n key code 36' ;;
                Down) script+=$'\n key code 125' ;;
                Up) script+=$'\n key code 126' ;;
                Right) script+=$'\n key code 124' ;;
                Tab) script+=$'\n key code 48' ;;
                Delete) script+=$'\n key code 117' ;;
                BackSpace) script+=$'\n key code 51' ;;
                Escape) script+=$'\n key code 53' ;;
                ctrl+k) script+=$'\n keystroke "k" using command down' ;;
                ctrl+n) script+=$'\n keystroke "n" using command down' ;;
                ctrl+o) script+=$'\n keystroke "o" using command down' ;;
                ctrl+f) script+=$'\n keystroke "f" using command down' ;;
                ctrl+z) script+=$'\n keystroke "z" using command down' ;;
                ctrl+v) script+=$'\n keystroke "v" using command down' ;;
                ctrl+c) script+=$'\n keystroke "c" using command down' ;;
                ctrl+comma) script+=$'\n keystroke "," using command down' ;;
            esac
            script+=$'\n delay 0.3'
        done
        osascript -e "$script"$'\nend tell'
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
        for key in "$@"; do
            case "$key" in
                ctrl+k) wtype -M ctrl k -m ctrl ;;
                ctrl+n) wtype -M ctrl n -m ctrl ;;
                ctrl+f) wtype -M ctrl f -m ctrl ;;
                ctrl+z) wtype -M ctrl z -m ctrl ;;
                ctrl+v) wtype -M ctrl v -m ctrl ;;
                ctrl+c) wtype -M ctrl c -m ctrl ;;
                ctrl+comma) wtype -M ctrl , -m ctrl ;;
                *) wtype -k "$key" ;;
            esac
            sleep 0.2
        done
    else
        xdotool key --delay 150 "$@"
    fi
}

wait_for_results() {
    local i
    for ((i = 0; i < $3 * 5; i++)); do
        grep -qF -- "results for \"$2\": " "$1" && return 0
        sleep 0.2
    done
    return 1
}

type_text() {
    if [ "$(uname)" = Darwin ]; then
        lamhix_in_front
        osascript -e "tell application \"System Events\" to keystroke \"$1\""
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
        wtype "$1"
    else
        xdotool type --delay 40 "$1"
    fi
    sleep 0.3
}
