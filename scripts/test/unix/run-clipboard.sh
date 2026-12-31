#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
begin clipboard
copied_before=$(clipboard)

open_with "6*7"; press Return; sleep 0.6
[ "$(clipboard)" = 42 ] && result OK "copy an answer" "6*7 put 42 on the clipboard" || result FAIL "copy an answer" "the clipboard has: $(clipboard)"

copy "first copied text"; sleep 1.5; copy "second copied text"; sleep 1.5
if ! $wayland; then open_with "clip "; check_arrow_back; fi
open_with "clip "; capture "$out/clipboard-history.png" "$log"
[[ "$(rows "clip ")" == "second copied text | first copied text"* ]] && result OK "history" "$(rows "clip " | cut -c1-60)" || copied FAIL "history" "it lists: $(rows "clip ")"
press Down ctrl+k Down Return; sleep 0.8
[ "$(clipboard)" = "first copied text" ] && result OK "copy from it" "the older text is on the clipboard again" || copied FAIL "copy from it" "the clipboard has: $(clipboard)"
if $mac; then
    copy_picture "$root/assets/lamhix-256.png"; sleep 2
    grep -q "copied image: 256 x 256" "$log" && result OK "a copied image" "it is in the history" || result FAIL "a copied image" "no 'copied image: 256 x 256' in the log"
    osascript -l JavaScript -e "ObjC.import('AppKit'); const board = \$.NSPasteboard.generalPasteboard; board.clearContents; delay(1.2); board.setStringForType('copied slowly', 'public.utf8-plain-text')" >/dev/null; sleep 1.5
    grep -q "copied slowly" "$kept/clipboard.json" && result OK "a slow copy" "it is in the history" || result FAIL "a slow copy" "it is not in $kept/clipboard.json"
fi
[ -z "$copied_before" ] || copy "$copied_before"
finish
