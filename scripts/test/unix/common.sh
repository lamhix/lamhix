root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
exe="${LAMHIX:-${CARGO_TARGET_DIR:-$root/target}/release/lamhix}"
out="${OUT:-$root/target/test-shots}"
mkdir -p "$out"

log="$out/lamhix.log"
another="$root/target/another/lamhix"
ai_port=18766

export LAMHIX_INSTANCE=test
mac=false; [ "$(uname)" = Darwin ] && mac=true
wayland=false; [ -z "${WAYLAND_DISPLAY:-}" ] || wayland=true
if $mac; then data="$HOME/Library/Application Support"; else data="${XDG_DATA_HOME:-$HOME/.local/share}"; fi
kept="$data/lamhix-test"

one_run_at_a_time() {
    trap leave EXIT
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
}
leave() {
    [ -z "${ai_server:-}" ] || no_made_up_ai
    [ -z "${part:-}" ] || cp "$log" "$out/lamhix-$part.log"
    [ "${LAMHIX_TEST_RUN:-}" = $$ ] || return 0
    stop_lamhix; rm -f "$root/target/test-run.pid"
}

wait_port() {
    local i; for ((i = 0; i < 50; i++)); do (: </dev/tcp/127.0.0.1/"$1") 2>/dev/null && return; sleep 0.1; done
}
runs() { pgrep -f -- "$1 --hidden" >/dev/null 2>&1; }
stop() {
    local i
    pkill -f -- "$1 --hidden" 2>/dev/null || return 0
    for ((i = 0; i < 25; i++)); do runs "$1" || break; sleep 0.2; done
    sleep 0.5
}
stop_lamhix() { stop "$exe"; }
wait_log() {
    local i
    for ((i = 0; i < $3 * 5; i++)); do grep -qE -- "$2" "$1" 2>/dev/null && return 0; sleep 0.2; done
    return 1
}
usual_files() {
    test_settings="$root/target/test-settings.toml"
    cp "$root/scripts/test/settings.toml" "$test_settings"
    rm -rf "$root/target/scripts"; mkdir -p "$root/target/scripts"
    cp "$root/scripts/test/scripts/"*.sh "$root/target/scripts/"
    rm -rf "$root/target/extensions"; mkdir -p "$root/target/extensions/hello"
    cp "$root/crates/lamhix-core/src/plugins/hello/"* "$root/target/extensions/hello/"
}
start_lamhix() {
    mkdir -p "$out/bin"
    LAMHIX_SETTINGS="$test_settings" LAMHIX_NAME=Desk LAMHIX_BIND=127.0.0.1 OLLAMA_HOST="127.0.0.1:$ai_port" \
        PATH="$out/bin:$PATH" RUST_LOG=lamhix=debug,lamhix_core=info,lamhix_link=debug \
        "$exe" --hidden 2>>"$log" &
    disown
    wait_log "$log" "scanned [0-9]+ apps" 12; sleep 1.5
    cp "$log" "$out/lamhix-start.log"
}
start_another() {
    local instance="$1" to="$2"; shift 2
    mkdir -p "${another%/*}"; [ -x "$another" ] || cp "$exe" "$another"
    : >"$to"
    env LAMHIX_INSTANCE="$instance" LAMHIX_BIND=127.0.0.1 RUST_LOG=lamhix=debug,lamhix_core=info,lamhix_link=debug \
        "$@" "$another" --hidden 2>>"$to" &
    disown
    wait_log "$to" "scanned [0-9]+ apps" 12; sleep 1.5
}
begin() {
    part=$1; one_run_at_a_time
    if runs "$exe"; then
        "$exe" hide; usual_files; : >"$log"
        return
    fi
    if [ -d "$kept" ]; then
        find "$kept" -mindepth 1 -maxdepth 1 ! -name ffmpeg ! -name paste-token -exec rm -rf {} +
    fi
    usual_files; : >"$log"; start_lamhix
}
finish() { "$exe" hide; [ $fails = 0 ]; exit; }

set_setting() {
    { echo "$1"; grep -v "^${1%% =*} = " "$test_settings"; } >"$test_settings.new"
    mv "$test_settings.new" "$test_settings"
}
has_hotkeys() { ! grep -q "no hotkeys on this desktop" "$out/lamhix-start.log"; }
count() { grep -cE -- "$1" "$log"; }
last() { grep -E -- "$1" "$log" | tail -1 | sed 's/^\[[^]]*\] //'; }
rows() { grep -F "results for \"$1\": " "$log" | tail -1 | sed 's/.*": //'; }
open_with() {
    local before i
    before=$(grep -cF "results for \"$1\": " "$log")
    "$exe" hide; sleep 0.3; "$exe" search "$1"
    for ((i = 0; i < 20; i++)); do [ "$(grep -cF "results for \"$1\": " "$log")" -gt "$before" ] && break; sleep 0.1; done
    sleep 0.5
}
open_setting() { open_with ""; press ctrl+comma; sleep 0.8; type_text "$1"; sleep 0.4; press Return; sleep 0.4; }
made_up_ai() {
    asked="$out/ai-asked.jsonl"; : >"$asked"
    python3 "$root/scripts/test/ai.py" serve $ai_port "$asked" & ai_server=$!
    wait_port $ai_port
    printf '#!/bin/sh\nexec python3 "%s" claude "%s" "$@"\n' "$root/scripts/test/ai.py" "$asked" >"$out/bin/claude"
    chmod +x "$out/bin/claude"
}
no_made_up_ai() { kill $ai_server 2>/dev/null; wait $ai_server 2>/dev/null; ai_server=; rm -f "$out/bin/"*; }
answered() { count "the AI answered: "; }
wait_for_answer() {
    local i; for ((i = 0; i < 50; i++)); do [ "$(answered)" -ge "$1" ] && break; sleep 0.2; done; sleep 0.5
}
last_asked() { tail -1 "$asked"; }
check_arrow_back() {
    mouse_in_lamhix "$log" 26 31 1; type_text "6*7"; sleep 0.4; capture "$out/$part-arrow.png" "$log"
    grep -A9 "back with the arrow" "$log" | grep -q 'results for "6\*7": 42' && result OK "the arrow back" "to the search" \
        || result FAIL "the arrow back" "see $part-arrow.png"
}

capture() {
    local line x y w h s
    line=$(grep -o 'window at .*' "$2" | tail -1)
    read -r _ _ x y w h _ s <<<"$line"
    [ -n "${s:-}" ] || { echo "no picture for $1: the log doesn't say where the window is" >&2; return 1; }
    if $mac; then
        screencapture -x -R"${x%.*},${y%.*},${w%.*},${h%.*}" "$1"
        return
    fi
    local px py pw ph
    px=$(awk "BEGIN{print int($x*$s)}"); py=$(awk "BEGIN{print int($y*$s)}")
    pw=$(awk "BEGIN{print int($w*$s)}"); ph=$(awk "BEGIN{print int($h*$s)}")
    if $wayland; then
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
copied() {
    if [ "$1" = FAIL ] && grep -q "copies are seen only while" "$out/lamhix-start.log"; then
        result SKIP "$2" "this desktop hides copies from other apps"
    else result "$@"; fi
}

clipboard() {
    if $mac; then pbpaste
    elif $wayland; then wl-paste -n 2>/dev/null
    elif command -v xclip >/dev/null; then xclip -o -selection clipboard 2>/dev/null
    else xsel -ob 2>/dev/null; fi
}
copy() {
    if $mac; then printf %s "$1" | pbcopy
    elif $wayland; then printf %s "$1" | wl-copy --type 'text/plain;charset=utf-8'
    elif command -v xclip >/dev/null; then printf %s "$1" | xclip -selection clipboard >/dev/null 2>&1
    else printf %s "$1" | xsel -ib >/dev/null 2>&1; fi
}
copy_picture() {
    if $mac; then osascript -e "set the clipboard to (read (POSIX file \"$1\") as «class PNGf»)"
    elif $wayland; then wl-copy --type image/png <"$1"
    else xclip -selection clipboard -t image/png -i "$1" >/dev/null 2>&1; fi
}

copy_file() {
    if $mac; then
        for _ in 1 2 3 4 5; do
            osascript -e "set the clipboard to (POSIX file \"$1\")" >/dev/null
            [[ "$(osascript -e "clipboard info")" != *furl* ]] || break
        done
    elif $wayland; then printf 'file://%s\r\n' "$1" | wl-copy --type text/uri-list
    else printf 'file://%s\r\n' "$1" | xclip -selection clipboard -t text/uri-list >/dev/null 2>&1; fi
}

shown() {
    if $mac; then
        osascript -l JavaScript -e 'ObjC.import("CoreGraphics");
            const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(
                $.kCGWindowListOptionOnScreenOnly | $.kCGWindowListExcludeDesktopElements, 0)));
            all.some(w => /^lamhix$/i.test(w.kCGWindowOwnerName) && w.kCGWindowLayer > 0)'
    elif [ -n "$(xdotool search --onlyvisible --class lamhix 2>/dev/null)" ]; then echo true
    else echo false; fi
}
chord() {
    if $mac; then
        local code; case "$1" in F7) code=98 ;; F8) code=100 ;; F9) code=101 ;; F10) code=109 ;; F11) code=103 ;; esac
        osascript -e "tell application \"System Events\" to key code $code using {control down, option down, shift down}"
    elif $wayland; then
        wtype -M ctrl -M alt -M shift -k "$1" -m shift -m alt -m ctrl
    else
        xdotool key "ctrl+alt+shift+$1"
    fi
}

beside() {
    local x y; read -r _ _ x y _ <<<"$(grep -o 'window at .*' "$1" | tail -1)"
    click $((${x%.*} - 40)) $((${y%.*} + 200)); sleep 1
}
in_editor() {
    if $mac; then osascript -e "tell application \"System Events\" to keystroke \"$1\" using command down" >/dev/null 2>&1
    elif $wayland; then wtype -M ctrl "$1" -m ctrl; else xdotool key "ctrl+$1"; fi
    sleep 0.6
}
edit_text() {
    if $mac; then open -e "$1"; else "${TEXT_EDITOR:-xdg-open}" "$1" >/dev/null 2>&1 & fi
}
close_text() {
    ! $mac || osascript -e "tell application \"System Events\" to tell process \"TextEdit\"
        repeat with one in (every window whose name is \"$1\")
            set value of attribute \"AXMinimized\" of one to false
            click button 1 of one
        end repeat
    end tell" >/dev/null 2>&1
}
click() {
    local side=Left button=0 x11=1; [ "${3:-}" != right ] || { side=Right; button=1; x11=3; }
    if $mac; then
        osascript -l JavaScript -e "ObjC.import('CoreGraphics');
            for (const kind of [\$.kCGEventMouseMoved, \$.kCGEvent${side}MouseDown, \$.kCGEvent${side}MouseUp]) {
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
    ! $mac || s=1
    at() { awk "BEGIN{print int(($1 + $2) * $s)}"; }
    local x1 y1 x2 y2; x1=$(at "$x" "$2"); y1=$(at "$y" "$3")
    if [ $# = 5 ]; then x2=$(at "$x" "$4"); y2=$(at "$y" "$5"); else x2=$x1; y2=$y1; times=$4; fi
    if $mac; then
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
    elif [ "$times" = 0 ]; then xdotool mousemove "$x1" "$y1"
    else xdotool mousemove "$x1" "$y1" sleep 0.1 click --repeat "$times" --delay 60 1; fi
    sleep 0.3
}

wheel_up_in_lamhix() {
    mouse_in_lamhix "$1" "$2" "$3" 0
    if $mac; then
        osascript -l JavaScript -e "ObjC.import('CoreGraphics');
            for (let turn = 0; turn < $4; turn++) {
                \$.CGEventPost(\$.kCGHIDEventTap, \$.CGEventCreateScrollWheelEvent2(null, 1, 1, 3, 0, 0)); delay(0.03);
            }" >/dev/null
    else xdotool click --repeat "$4" --delay 30 4; fi
    sleep 0.3
}

lamhix_in_front() {
    $mac || return 0
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
        [ "$(shown)" = true ] && return 0
        sleep 0.2
    done
    echo "STOP: the test copy's window is not on screen; no keys were pressed (line ${BASH_LINENO[1]})" >&2
    pkill -f -- "$exe --hidden" 2>/dev/null
    exit 1
}

press() {
    if $mac; then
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
                ctrl+a) script+=$'\n keystroke "a" using command down' ;;
                ctrl+comma) script+=$'\n keystroke "," using command down' ;;
            esac
            script+=$'\n delay 0.3'
        done
        osascript -e "$script"$'\nend tell'
    elif $wayland; then
        for key in "$@"; do
            case "$key" in
                ctrl+k) wtype -M ctrl k -m ctrl ;;
                ctrl+n) wtype -M ctrl n -m ctrl ;;
                ctrl+f) wtype -M ctrl f -m ctrl ;;
                ctrl+z) wtype -M ctrl z -m ctrl ;;
                ctrl+v) wtype -M ctrl v -m ctrl ;;
                ctrl+c) wtype -M ctrl c -m ctrl ;;
                ctrl+a) wtype -M ctrl a -m ctrl ;;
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
    for ((i = 0; i < $2 * 5; i++)); do
        grep -qF -- "results for \"$1\": " "$log" && return 0
        sleep 0.2
    done
    return 1
}

type_text() {
    if $mac; then
        lamhix_in_front
        osascript -e "tell application \"System Events\" to keystroke \"$1\""
    elif $wayland; then
        wtype "$1"
    else
        xdotool type --delay 40 "$1"
    fi
    sleep 0.3
}
