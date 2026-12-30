#!/usr/bin/env bash
# Checks turning files into another kind on Linux and macOS: every kind from a terminal, then
# in the window with files that were copied, files selected in the file manager, a size to
# stay under, and one that goes on and is stopped. FFmpeg is fetched for the test copy, once.
# About a minute and a half.
#
# Leave the keyboard and the mouse alone while it runs. It needs the tools of
# run-interactive.sh, and python3 to make the files. TERMINAL_ONLY=1 leaves out the window.
set -uo pipefail
source "$(dirname "$0")/common.sh"
command -v python3 >/dev/null || { result SKIP "converting files" "python3 isn't installed"; exit 0; }
one_run_at_a_time
log="$out/lamhix-convert.log"
files="$root/target/test-convert"; rm -rf "$files"; mkdir -p "$files/pick"

# A tone, a photo with noise in it, a table, subtitles and a letter.
python3 - "$files" <<'PY'
import math, random, struct, sys, wave, zipfile, zlib
folder = sys.argv[1] + "/"
with wave.open(folder + "tone.wav", "wb") as tone:
    tone.setparams((1, 2, 44100, 0, "NONE", ""))
    tone.writeframes(b"".join(struct.pack("<h", int(8000 * math.sin(i * 0.06))) for i in range(44100 * 6)))
random.seed(7)
width, height = 1200, 800
rows = bytearray()
for y in range(height):
    rows.append(0)
    for x in range(width):
        off = random.randrange(24)
        rows += bytes((60 + x * 120 // width + off, 90 + y * 130 // height + off, 190 - x * 60 // width + off))
def part(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
head = part(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
png = b"\x89PNG\r\n\x1a\n" + head + part(b"IDAT", zlib.compress(bytes(rows), 6)) + part(b"IEND", b"")
open(folder + "photo.png", "wb").write(png)
open(folder + "people.csv", "w").write("name,age\nSara,31\nOmar,28\n")
open(folder + "talk.srt", "w").write("1\n00:00:01,000 --> 00:00:02,500\nHello <i>there</i>\n")
with zipfile.ZipFile(folder + "letter.docx", "w") as letter:
    letter.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        "<w:body><w:p><w:r><w:t>Dear Sara,</w:t></w:r></w:p></w:body></w:document>")
PY

# From a terminal: its words are in $told, its exit code in $code.
# All that the log says about it goes to convert-why.txt.
why="$out/convert-why.txt"; : >"$why"
convert() {
    told=$("$exe" convert "$@" 2>"$files/said"); code=$?
    [ -n "$told" ] || told=$(tail -n 1 "$files/said")
    cat "$files/said" >>"$why"; rm -f "$files/said"
    told=${told//"$files/"/}
}
bytes() { wc -c <"$1" 2>/dev/null | tr -d ' '; }
wait_file() { # $1 = the file, $2 = seconds
    local i
    for ((i = 0; i < ${2:-20} * 5; i++)); do [ -e "$1" ] && return 0; sleep 0.2; done
    return 1
}

# What takes FFmpeg says so, and gets it only when it is told to.
rm -rf "$data/lamhix-test/ffmpeg"
if ! command -v ffmpeg >/dev/null; then
    convert "$files/tone.wav" to mp3
    [ $code = 1 ] && [[ "$told" == *--download* ]] && result OK "it needs FFmpeg" "$told" || result FAIL "it needs FFmpeg" "$told"
fi
convert --download "$files/tone.wav" to mp3
[ $code = 0 ] && [ "$(bytes "$files/tone.mp3")" -lt 200000 ] && result OK "sound" "$told" \
    || { result FAIL "sound" "$told"; exit 1; }
ffmpeg="$data/lamhix-test/ffmpeg/ffmpeg"; [ -x "$ffmpeg" ] || ffmpeg=ffmpeg
make_film() { "$ffmpeg" -loglevel error -nostdin -y -f lavfi -i "$1" -c:v libx264 -preset ultrafast "$files/$2"; }
make_film "testsrc2=s=640x360:r=25:d=2" short.mov
make_film "testsrc2=s=1920x1080:r=30:d=40" film.mov

# Each: a file, what is asked, the copy, and a pattern for how that begins.
check() {
    convert "$files/$1" $2
    if [ $code = 0 ] && head -c 48 "$files/$3" 2>/dev/null | LC_ALL=C grep -aq "$4"; then
        result OK "$1 $2" "$told"
    else
        result FAIL "$1 $2" "$told"
    fi
}
check photo.png "to jpg" photo.jpg JFIF
check photo.png "to webp" photo.webp WEBP
check photo.png "to avif" photo.avif ftypavif
check photo.png "to pdf" photo.pdf "^%PDF"
check photo.png smaller "photo smaller.png" PNG
check photo.png "to bmp" photo.bmp "^BM"
check tone.wav "to flac" tone.flac "^fLaC"
check tone.wav "to ogg" tone.ogg "^OggS"
check short.mov "to mp4" short.mp4 ftyp
check short.mov "to webm" short.webm webm
check short.mov "to gif" short.gif "^GIF89a"
check people.csv "to json" people.json "^\["
check talk.srt "to vtt" talk.vtt "^WEBVTT"
check letter.docx "to text" letter.txt "^Dear Sara,"
check photo.pdf "to png" "photo 2.png" PNG
# On Linux it takes LibreOffice or a browser, and says so where there is none.
convert "$files/letter.docx" to pdf
if [ $code = 0 ] && head -c 4 "$files/letter.pdf" | grep -aq "%PDF"; then
    result OK "letter.docx to pdf" "$told"
    cp "$files/letter.pdf" "$files/again.pdf"
    convert "$files/again.pdf" to text; grep -q "Dear Sara" "$files/again.txt" \
        && result OK "the letter is in it" "" || result FAIL "the letter is in it" "$told"
elif [[ "$told" == *"takes LibreOffice"* ]]; then
    result SKIP "letter.docx to pdf" "neither LibreOffice nor a browser is installed"
else
    result FAIL "letter.docx to pdf" "$told $(grep -A 3 "not printed\|too long" "$why" | tail -n 4 | tr '\n' ' ')"
fi
convert "$files/photo.jpg" to jpg under 60 kb
[ $code = 0 ] && [ "$(bytes "$files/photo smaller.jpg")" -le 60000 ] && result OK "under a size" "$told" || result FAIL "under a size" "$told"
convert "$files/short.mov" to mp3
[ $code = 1 ] && [[ "$told" == *"no sound"* ]] && result OK "no sound in it" "$told" || result FAIL "no sound in it" "$told"
convert "$files/photo.pdf" "$files/photo.pdf" merge
[ $code = 0 ] && result OK "one PDF of two" "$told" || result FAIL "one PDF of two" "$told"
convert "$files/photo merged.pdf" to jpg
[ $code = 0 ] && [ "$(ls "$files/photo merged")" = "$(printf 'Page 1.jpg\nPage 2.jpg')" ] \
    && result OK "a picture of each page" "$told" || result FAIL "a picture of each page" "$told"
[ -z "${TERMINAL_ONLY:-}" ] || { [ $fails = 0 ]; exit; }

# In the window.
copy_file() {
    if [ "$(uname)" = Darwin ]; then osascript -e "set the clipboard to (POSIX file \"$1\")"
    elif [ -n "${WAYLAND_DISPLAY:-}" ]; then printf 'file://%s\r\n' "$1" | wl-copy --type text/uri-list
    else printf 'file://%s\r\n' "$1" | xclip -selection clipboard -t text/uri-list >/dev/null 2>&1; fi
}
open_with() { "$exe" hide; sleep 0.3; "$exe" search "$1"; sleep 0.8; }
find "$files" -maxdepth 1 -type f ! -name photo.png ! -name film.mov ! -name short.mov -delete
start_lamhix "$log"
copy_file "$files/photo.png"
open_with "to jpg"; capture "$out/convert-row.png" "$log"; press Return
wait_file "$files/photo.jpg" && result OK "copied, to jpg" "" || result FAIL "copied, to jpg" "$(tail -1 "$log")"
sleep 0.7; capture "$out/convert-done.png" "$log"
type_text "webp under 90 kb"; capture "$out/convert-choose.png" "$log"; press Return
wait_file "$files/photo.webp" && [ "$(bytes "$files/photo.webp")" -le 90000 ] \
    && result OK "typed in the window" "webp under 90 kb" || result FAIL "typed in the window" "$(tail -1 "$log")"
# The arrow at the top goes back to the search, which stays open.
if [ -z "${WAYLAND_DISPLAY:-}" ]; then
    mouse_in_lamhix "$log" 26 31 1; type_text "6*7"; sleep 0.4; capture "$out/convert-arrow.png" "$log"
    grep -A9 "back with the arrow" "$log" | grep -q 'results for "6\*7": 42' && result OK "the arrow back" "to the search" \
        || result FAIL "the arrow back" "see convert-arrow.png"
fi
press Escape Escape

# Selected in the file manager, with the clipboard as it was.
cp "$files/short.mov" "$files/pick/"
selected=
if [ "$(uname)" = Darwin ]; then
    front=$(osascript -e 'id of application (path to frontmost application as text)')
    open -R "$files/pick/short.mov"; sleep 2; selected=yes
elif command -v thunar >/dev/null; then
    thunar "$files/pick" >/dev/null 2>&1 & sleep 4
    if [ -n "${WAYLAND_DISPLAY:-}" ]; then wtype -M ctrl a -m ctrl; else xdotool key ctrl+a; fi
    sleep 0.5; capture "$out/convert-pick.png" "$log"; selected=yes
fi
if [ -n "$selected" ]; then
    copy kept
    open_with "to gif"; press Return
    wait_file "$files/pick/short.gif" && result OK "selected files" "" || result FAIL "selected files" "$(tail -1 "$log")"
    [ "$(clipboard)" = kept ] && result OK "the clipboard stays" "" || result FAIL "the clipboard stays" "it has: $(clipboard)"
    sleep 0.7; capture "$out/convert-video.png" "$log"
    press Escape Escape
    if [ "$(uname)" = Darwin ]; then
        osascript -e 'tell application "Finder" to close front window' >/dev/null
        # Another window of Finder would be next, and what is selected there would be taken.
        open -b "$front"; sleep 2
    else pkill -xi thunar; fi
else
    result SKIP "selected files" "Thunar isn't installed"
fi

# The dialog that asks for files is a window of Lamhix on macOS: it stays when the launcher
# hides, and the launcher opens over it and stays too.
if [ "$(uname)" = Darwin ]; then
    # Which of the two is on the screen: "dialog", "launcher", both or neither.
    windows() {
        osascript -l JavaScript -e 'ObjC.import("CoreGraphics");
            const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(
                $.kCGWindowListOptionOnScreenOnly | $.kCGWindowListExcludeDesktopElements, 0)))
                .filter(w => /^lamhix$/i.test(w.kCGWindowOwnerName) && w.kCGWindowBounds.Height > 150);
            [all.some(w => w.kCGWindowLayer != 101) && "dialog", all.some(w => w.kCGWindowLayer == 101) && "launcher"]
                .filter(Boolean).join(" ")'
    }
    front() { osascript -e 'tell application "System Events" to name of first process whose frontmost is true'; }
    expect() { # $1 = name, $2 = what is to be there, $3 = a picture
        screencapture -x "$out/$3"; local is; is=$(windows)
        [ "$is" = "$2" ] && result OK "$1" "" || result FAIL "$1" "there is: ${is:-nothing}, wanted: ${2:-nothing}. See $3"
    }
    chosen() { grep -c "files to convert: 1" "$log"; }
    was=$(front); copy_file "$files/photo.png"
    # Nothing is selected in the app in front, which it has to find out quickly.
    before=$(grep -c "conversion opened" "$log"); open_with "convert files"; press Return
    for ((i = 0; i < 60; i++)); do [ "$(grep -c "conversion opened" "$log")" -gt "$before" ] && break; sleep 0.1; done
    took=$(awk -F'[T:Z ]' '/run ConvertFiles/ { from = $2 * 3600 + $3 * 60 + $4 } /conversion opened/ { till = $2 * 3600 + $3 * 60 + $4 } END { print till - from }' "$log")
    [ "$took" -ge 0 ] && [ "$took" -le 2 ] && result OK "nothing selected" "after about $took s" || result FAIL "nothing selected" "after about $took s"
    sleep 1; press ctrl+o; sleep 3
    expect "the dialog stays" "dialog" convert-dialog.png
    [[ "$(front)" =~ ^[Ll]amhix$ ]] && result OK "the dialog has the keys" "" || result FAIL "the dialog has the keys" "in front: $(front)"
    "$exe" search "6*7"; sleep 2; expect "Lamhix over the dialog" "dialog launcher" convert-dialog-over.png
    "$exe" hide; sleep 1; expect "the dialog after it" "dialog" convert-dialog-after.png
    if [[ "$(front)" =~ ^[Ll]amhix$ ]]; then
        before=$(chosen); cp "$files/photo.png" "$files/pick/other.png"
        osascript -e "tell application \"System Events\"
            keystroke \"g\" using {command down, shift down}
            delay 1.5
            keystroke \"$files/pick/other.png\"
            delay 1.5
            key code 36
            delay 1.5
            key code 36
        end tell"
        sleep 2; [ "$(chosen)" -gt "$before" ] && result OK "a file chosen" "" || result FAIL "a file chosen" "$(tail -1 "$log")"
        expect "Lamhix comes back" "launcher" convert-dialog-chosen.png
        # Closed without choosing: the file from before is still there.
        before=$(grep -c "conversion opened" "$log"); press ctrl+o; sleep 2
        osascript -e 'tell application "System Events" to key code 53'; sleep 2
        expect "none chosen" "launcher" convert-dialog-none.png
        [ "$(grep -c "conversion opened" "$log")" -gt "$before" ] && result OK "the one from before" "" || result FAIL "the one from before" "see convert-dialog-none.png"
    fi
    "$exe" hide; sleep 1; expect "all closed" "" convert-dialog-closed.png
    [ "$(front)" = "$was" ] && result OK "back to the app before" "$was" || result FAIL "back to the app before" "in front: $(front), before: $was"
fi

# A long one that is left alone, gone back to, and stopped.
copy_file "$files/film.mov"
open_with "convert files"; press Return; sleep 1.5
type_text webm; press Return; sleep 2; capture "$out/convert-working.png" "$log"
press Escape; sleep 0.5; capture "$out/convert-goes-on.png" "$log"
pgrep -x ffmpeg >/dev/null && result OK "it goes on" "while something else is searched" || result FAIL "it goes on" "$(tail -1 "$log")"
press Return; sleep 0.6; capture "$out/convert-back.png" "$log"
press Return; sleep 1
if ! pgrep -x ffmpeg >/dev/null && ! ls "$files" | grep -q "film.*webm\|lamhix"; then result OK "stopped" "nothing half done is left"
else result FAIL "stopped" "$(ls "$files" | tr '\n' ' ')"; fi
"$exe" hide; pkill -f -- "$exe --hidden"
[ $fails = 0 ]
