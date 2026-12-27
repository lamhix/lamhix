"""A stand-in for the AIs that Lamhix can ask, so the checks need no account and no network.

    python ai.py serve PORT LOG   answers as Ollama does, on this computer only
    python ai.py claude LOG       answers as the program of Claude Code does; it is signed out
                                  while there is a file LOG.signed-out

LOG gets a line of JSON for each question. A text with "teh" in it comes back with "the".
"""

import http.server
import json
import os
import sys
import time

ANSWER = """The sky is **blue** because air scatters *blue* light the most.

- Red goes straight on
- Blue goes everywhere

```
light(450)
```
"""


def answer(turns):
    last = turns[-1]["content"]
    if "teh" in last:
        inside = last.replace("<text>", "").replace("</text>", "").strip()
        return inside.replace("teh", "the")
    if "planets" in last:
        return "Three of the eight:\n\n1. **Mars**\n2. **Venus**\n3. **Saturn**\n"
    asked = sum(turn["role"] == "user" for turn in turns)
    return ANSWER if asked == 1 else f"That was question {asked}."


def pieces(text):
    return [text[at : at + 12] for at in range(0, len(text), 12)]


def note(log, turns, instructions):
    with open(log, "a", encoding="utf-8") as file:
        file.write(json.dumps({"instructions": instructions, "turns": turns}) + "\n")


class Ollama(http.server.BaseHTTPRequestHandler):
    log = ""

    def log_message(self, *_):
        pass

    def start(self):
        self.send_response(200)
        self.send_header("Content-Type", "application/x-ndjson")
        self.end_headers()

    def do_GET(self):
        self.start()
        self.wfile.write(json.dumps({"models": [{"name": "pretend:1b", "model": "pretend:1b"}]}).encode())

    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        turns = [m for m in asked["messages"] if m["role"] != "system"]
        note(self.log, turns, next((m["content"] for m in asked["messages"] if m["role"] == "system"), ""))
        self.start()
        time.sleep(0.3)
        for piece in pieces(answer(turns)):
            self.say({"message": {"role": "assistant", "content": piece}, "done": False})
            time.sleep(0.02)
        self.say({"message": {"role": "assistant", "content": ""}, "done": True, "done_reason": "stop"})

    def say(self, line):
        self.wfile.write((json.dumps(line) + "\n").encode())
        self.wfile.flush()


def account(log, wish):
    out = log + ".signed-out"
    if wish == "login":
        print("Opening browser to sign in...", flush=True)
        time.sleep(2)
        os.remove(out)
    signed_in = not os.path.exists(out)
    print(json.dumps({"loggedIn": signed_in, "email": "sam@example.com" if signed_in else None}))
    sys.exit(0 if signed_in else 1)


def claude(log):
    if sys.argv[3:4] == ["auth"]:
        account(log, sys.argv[4])
    turns = [{"role": "user", "content": sys.stdin.buffer.read().decode("utf-8")}]
    note(log, turns, " ".join(sys.argv[3:]))

    def say(line):
        print(json.dumps(line), flush=True)

    for piece in pieces(answer(turns)):
        delta = {"type": "text_delta", "text": piece}
        say({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": delta}})
    say({"type": "result", "subtype": "success", "is_error": False, "result": answer(turns)})


if sys.argv[1] == "serve":
    Ollama.log = sys.argv[3]
    http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[2])), Ollama).serve_forever()
else:
    claude(sys.argv[2])
