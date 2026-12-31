#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/common.sh"
command -v python3 >/dev/null || { result SKIP "starting again" "python3 isn't installed"; exit 0; }
begin restart
made_up_ai; set_setting 'ai = "ollama"'
before=$(answered); open_with "ai name three planets"; press Return; wait_for_answer $((before + 1))
"$exe" hide; stop_lamhix

old="$root/target/extensions/notes"; rm -rf "$old"; mkdir -p "$old"
python3 - "$root/crates/lamhix-core/src/store.json" "$old" <<'PY'
import json, pathlib, re, sys
listed, home = sys.argv[1], pathlib.Path(sys.argv[2])
files = next(e["files"] for e in json.load(open(listed, encoding="utf-8"))["extensions"] if e["id"] == "notes")
(home / "extension.toml").write_text(re.sub(r"(?m)^version = \d+", "version = 1", files["extension.toml"]), encoding="utf-8")
(home / "main.js").write_text('export const search = () => [{ title: "The old one" }];')
(home / ".from-store").write_text("extension.toml\nmain.js")
PY
: >"$log"; start_lamhix
open_with "ai"; press Return; sleep 0.8; capture "$out/restart-chat.png" "$log"
grep -q "conversation opened" "$log" && grep -q "name three planets" "$kept/chats.json" && result OK "a chat" "it is there after a restart" \
    || result FAIL "a chat" "$(head -c 200 "$kept/chats.json" 2>&1)"
grep -q "extension notes is up to date again" "$log" && ! grep -q "The old one" "$old/main.js" \
    && result OK "extension update" "an old Notes was replaced by the store's" \
    || result FAIL "extension update" "no 'extension notes is up to date again' in the log"
no_made_up_ai
finish
