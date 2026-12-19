# Lamhix sends one JSON request per line on stdin; answer with one JSON line on stdout.
import json
import sys
from urllib.parse import quote


def items(name, loud=False):
    greeting = f"Hello, {name or 'there'}!"
    if loud:
        greeting = greeting.upper()
    return [
        {
            "title": greeting,
            "subtitle": "Enter copies it",
            "action": {"type": "copy", "text": greeting},
        },
        {
            "title": "Say it louder",
            "icon": "📣",
            "action": {"type": "run", "id": "louder"},
        },
        {
            "title": "Search the web for it",
            "icon": "🔎",
            "action": {"type": "open", "target": "https://duckduckgo.com/?q=" + quote(name)},
        },
    ]


for line in sys.stdin:
    request = json.loads(line)
    if request["type"] == "search":
        reply = {"type": "items", "id": request["id"], "items": items(request["query"])}
    elif request["action"] == "louder":
        reply = {"type": "items", "id": request["id"], "items": items(request["query"], loud=True)}
    else:
        reply = {"type": "close", "id": request["id"]}
    print(json.dumps(reply, ensure_ascii=False), flush=True)
