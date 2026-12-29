"""A stand-in for the AIs that Lamhix can ask, so the checks need no account and no network.

    python ai.py serve PORT LOG   answers as Ollama does, on this computer only
    python ai.py claude LOG       answers as the program of Claude Code does; it is signed out
                                  while there is a file LOG.signed-out

LOG gets a line of JSON for each question: who was asked, what was said, and how many
files went with it. A text with "teh" in it comes back with "the", and a scheduled task as its
JSON: it knows "every day at 9:00", "in 3s" and "remind me", also with "evry". Changes of the settings
are what it finds of CHANGES in the text.
"""

import http.server
import json
import os
import re
import sys
import time

ANSWER = """The sky is **blue** because air scatters *blue* light the most.

- Red goes straight on
- Blue goes everywhere

```
light(450)
```
"""


def task(typed):
    """What a scheduled task is, as Lamhix wants it."""
    does = "remind" if typed.startswith("remind me ") else "open"
    text = typed.removeprefix("remind me ")
    if soon := re.search(r"in (\d+)s ", text):
        when = {"repeat": "once", "minutes": int(soon[1]) / 60}
    elif soon := re.search(r"eve?ry day at (\d+:\d+) ", text):
        when = {"repeat": "days", "days": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"], "time": soon[1].zfill(5)}
    else:
        return json.dumps({"unclear": "When should that be?"})
    what = text.replace(soon[0], "").removeprefix("to ").removeprefix("open ")
    if what.startswith("ask "):
        does, what = "ask", what.removeprefix("ask ")
    return json.dumps({"do": does, "what": what, **when})


CHANGES = {
    "dark theme": {"setting": "theme", "to": "dark"},
    "light theme": {"setting": "theme", "to": "light"},
    "no clipboard": {"setting": "clipboard_history", "to": False},
    "blue": {"setting": "accent", "to": "blue"},
    "pink": {"setting": "accent", "to": "pink"},
    "clipboard with ctrl shift y": {"hotkey": "Clipboard History", "to": "Ctrl+Shift+Y"},
    "lock with ctrl shift y": {"hotkey": "Lock Screen", "to": "ctrl + shift + y"},
}


def settings(typed):
    """What changes in the settings, as Lamhix wants it."""
    changes = [change for words, change in CHANGES.items() if words in typed]
    return json.dumps({"changes": changes} if changes else {"unclear": "What should change?"})


def answer(turns, web=False, instructions=""):
    last = turns[-1]["content"]
    if "They typed:\n" in last:
        typed = last.split("They typed:\n")[1]
        return settings(typed) if "changes of the settings" in instructions else task(typed)
    if web:
        pages = "[Weather](https://example.com/weather)\n- [News](https://news.example.org/today)"
        return f"It is sunny.\n\nSources:\n- {pages}"
    if turns[-1].get("files"):
        return "It is a picture with three circles."
    if "shorter" in last:
        return "Air scatters blue light."
    if "a short note" in last:
        return "Here is a note."
    if "teh" in last:
        inside = last.replace("<text>", "").replace("</text>", "").strip()
        return inside.replace("teh", "the")
    if "planets" in last:
        return "Three of the eight:\n\n1. **Mars**\n2. **Venus**\n3. **Saturn**\n"
    asked = sum(turn["role"] == "user" for turn in turns)
    return ANSWER if asked == 1 else f"That was question {asked}."


def pieces(text):
    return [text[at : at + 12] for at in range(0, len(text), 12)]


def note(log, turns, instructions, model=None):
    with open(log, "a", encoding="utf-8") as file:
        file.write(json.dumps({"model": model, "instructions": instructions, "turns": turns}) + "\n")


def said(turn):
    """A turn with its files only counted."""
    content, files = turn["content"], len(turn.get("images", []))
    if isinstance(content, list):
        files = sum(part["type"] != "text" for part in content)
        content = "\n".join(part["text"] for part in content if part["type"] == "text")
    return {"role": turn["role"], "content": content, "files": files}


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
        models = [{"name": name, "model": name} for name in ("pretend:1b", "pretend:2b")]
        self.wfile.write(json.dumps({"models": models}).encode())

    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        turns = [said(m) for m in asked["messages"] if m["role"] != "system"]
        instructions = next((m["content"] for m in asked["messages"] if m["role"] == "system"), "")
        note(self.log, turns, instructions, asked["model"])
        self.start()
        time.sleep(0.3)
        for piece in pieces(answer(turns, False, instructions)):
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
    question, told = sys.stdin.buffer.read().decode("utf-8"), sys.argv[3:]
    if "--input-format" in told:
        turns = [said(json.loads(line)["message"]) for line in question.splitlines()]
    else:
        turns = [{"role": "user", "content": question}]
    model = told[told.index("--model") + 1] if "--model" in told else None
    note(log, turns, " ".join(told), model)
    text = answer(turns, "WebSearch" in told, " ".join(told))

    def say(line):
        print(json.dumps(line), flush=True)

    for piece in pieces(text):
        delta = {"type": "text_delta", "text": piece}
        say({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": delta}})
    say({"type": "result", "subtype": "success", "is_error": False, "result": text})


if sys.argv[1] == "serve":
    Ollama.log = sys.argv[3]
    http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[2])), Ollama).serve_forever()
else:
    claude(sys.argv[2])
