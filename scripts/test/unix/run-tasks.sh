#!/usr/bin/env bash
# Checks scheduled tasks on Linux and macOS: a reminder, a script and a question that come in
# a few seconds, pausing, changing, deleting and undoing, and what was missed while Lamhix was
# closed. The AI that works them out and answers the question is made up
# (scripts/test/ai.py). About two minutes.
#
# Leave the keyboard and the mouse alone while it runs. It needs the tools of
# run-interactive.sh, and python3. Two or three notifications show up.
set -uo pipefail
source "$(dirname "$0")/common.sh"
one_run_at_a_time
log="$out/lamhix-tasks.log"; asked="$out/tasks-asked.jsonl"; : >"$asked"; port=18767
kept="$data/lamhix-test/tasks.json"; rm -f "$kept" "$data/lamhix-test/chats.json"
python3 "$root/scripts/test/ai.py" serve $port "$asked" & server=$!
export OLLAMA_HOST="127.0.0.1:$port"
answered_by_ollama() { { echo 'ai = "ollama"'; cat "$test_settings"; } >"$test_settings.new"; mv "$test_settings.new" "$test_settings"; }
start_lamhix "$log"
started=$SECONDS

open_with() { "$exe" hide; sleep 0.3; "$exe" search "$1"; sleep 0.8; }
rows() { grep -F "results for \"$1\": " "$log" | tail -1 | sed 's/.*": //'; }
wait_for() { # $1 = what the log is to say, $2 = seconds
    local i; for ((i = 0; i < $2 * 5; i++)); do grep -q -- "$1" "$log" && return 0; sleep 0.2; done; return 1
}
said() { # $1 = name, $2 = what the log is to say, $3 = seconds
    wait_for "$2" "$3" && result OK "$1" "$(grep -- "$2" "$log" | tail -1 | sed 's/^\[[^]]*\] //')" || result FAIL "$1" "$(tail -1 "$log")"
}

# Type it, have the AI work it out, and take what it made of it.
schedule() { open_with "$1"; press Return; sleep 1.5; press Return; sleep 0.5; }

open_with "schedule greet Sam"; [[ "$(rows "schedule greet Sam")" != *"Schedule: "* ]] && result OK "without an AI" "it isn't offered" || result FAIL "without an AI" "$(rows "schedule greet Sam")"
"$exe" hide; answered_by_ollama; sleep 1
open_with "schedule "; capture "$out/tasks-none.png" "$log"
[[ "$(rows "schedule ")" == "Every weekday at 9 open"* ]] && result OK "examples" "" || result FAIL "examples" "$(rows "schedule ")"
open_with "schedule greet Sam"; [[ "$(rows "schedule greet Sam")" == "Schedule: greet Sam"* ]] && result OK "with an AI" "$(rows "schedule greet Sam")" || result FAIL "with an AI" "$(rows "schedule greet Sam")"
press Return; sleep 1.5; capture "$out/tasks-unclear.png" "$log"
[[ "$(rows "schedule greet Sam")" == "When should that be?"* ]] && result OK "without a time" "it asks for one" || result FAIL "without a time" "$(rows "schedule greet Sam")"
open_with "every day at 9:00 greet Sam"; [[ "$(rows "every day at 9:00 greet Sam")" != *"Schedule"* ]] && result OK "only after schedule" "" || result FAIL "only after schedule" "$(rows "every day at 9:00 greet Sam")"
typed="schedule evry day at 9:00 greet Sam"
open_with "$typed"; capture "$out/tasks-typed.png" "$log"; press Return; sleep 1.5; capture "$out/tasks-new.png" "$log"
[[ "$(rows "$typed")" == "Test Greeting"* ]] && result OK "what to do" "$(rows "$typed")" || result FAIL "what to do" "$(rows "$typed")"
press Return; sleep 0.8; capture "$out/tasks-list.png" "$log"
grep -q '"argument": "Sam"' "$kept" && [[ "$(rows "schedule ")" == "Test Greeting"* ]] && result OK "schedule it" "" || result FAIL "schedule it" "$(rows "schedule ")"

# The first come only 20 seconds after the start.
schedule "schedule in 2s greet Lina"
schedule "schedule remind me in 3s to drink water"
schedule "schedule in 4s ask why is the sky blue"; "$exe" hide
said "a script" "scheduled task: Test Greeting" 30
[ $((SECONDS - started)) -ge 13 ] && result OK "not at the start" "it lets the computer start first" || result FAIL "not at the start" "after $((SECONDS - started)) seconds"
said "a reminder" "scheduled task: drink water" 10
said "a question" "the AI answered: " 10
sleep 1; [ "$(grep -c "finished: Well" "$log")" = 3 ] && result OK "all went well" "" || result FAIL "all went well" "$(grep "finished: " "$log" | tail -1)"
open_with "schedule sky"; press Down ctrl+k Down Return; sleep 0.8; capture "$out/tasks-answers.png" "$log"
grep -q "conversation opened" "$log" && result OK "its answers" "in a chat of its own" || result FAIL "its answers" "$(tail -1 "$log")"

# Under the row for a new one.
open_with "schedule sam"; press Down ctrl+k Down Return; sleep 0.6
grep -q '"paused": true' "$kept" && result OK "pause" "" || result FAIL "pause" "$(rows "schedule sam")"
press ctrl+k Down Return; sleep 0.6
grep -q '"paused": true' "$kept" && result FAIL "go on" "" || result OK "go on" ""
# Delete is the last of the actions, and Change… is above it.
press ctrl+k Up Return; sleep 0.6
grep -q '"argument": "Sam"' "$kept" && result FAIL "delete" "it is still there" || result OK "delete" ""
press ctrl+z; sleep 0.6
grep -q '"argument": "Sam"' "$kept" && result OK "undo it" "$(grep -o "undone: .*" "$log" | tail -1)" || result FAIL "undo it" "$(tail -1 "$log")"
before=$(grep -c '"title"' "$kept")
open_with "schedule sam"; press Down ctrl+k Up Up Return; sleep 0.6; capture "$out/tasks-change.png" "$log"; press Return; sleep 1.5; press Return; sleep 0.6
[ "$(grep -c '"title"' "$kept")" = "$before" ] && result OK "change" "it takes the place of the old one" || result FAIL "change" "$(rows "schedule ")"

# What came while Lamhix was closed: a script is made up for, the volume is not.
schedule "schedule every day at 23:59 open volume up"; "$exe" hide
pkill -f -- "$exe --hidden"; sleep 1
python3 - "$kept" <<'PY'
import json, sys, time
tasks = json.load(open(sys.argv[1]))
for task in tasks:
    if task["next"]:
        task["next"] = int(time.time()) - 3600
json.dump(tasks, open(sys.argv[1], "w"))
PY
start_lamhix "$log"
said "afterwards" "scheduled task: Test Greeting" 30
said "not everything" "missed: Volume Up" 5
sleep 1.5; open_with "schedule "; capture "$out/tasks-missed.png" "$log"
[ "$(grep -c "scheduled task: " "$log")" = 1 ] && result OK "once" "" || result FAIL "once" "$(grep -c "scheduled task: " "$log") times"

"$exe" hide; pkill -f -- "$exe --hidden"; kill $server 2>/dev/null
rm -f "$kept" "$data/lamhix-test/chats.json"
[ $fails = 0 ]
