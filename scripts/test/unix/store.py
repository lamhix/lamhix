#!/usr/bin/env python3
"""Runs every extension of the store in the real Lamhix, without its window.

    python3 scripts/test/unix/store.py LAMHIX FOLDER

Puts the extensions of the built-in list in FOLDER and asks each for the `examples` in its
extension.toml, as the launcher does. Notes also writes, ticks and deletes one. Services on
the internet are asked, so it needs a connection. Exit code 1 if one of them failed.
"""
import json
import pathlib
import queue
import re
import shutil
import subprocess
import sys
import threading
import time

# Titles are in many languages, whatever the terminal is set to.
sys.stdout.reconfigure(encoding="utf-8")
exe, folder = sys.argv[1], pathlib.Path(sys.argv[2])
root = pathlib.Path(__file__).resolve().parents[3]
listed = json.loads((root / "crates/lamhix-core/src/store.json").read_text(encoding="utf-8"))
failed = 0


class Extension:
    def __init__(self, home):
        self.process = subprocess.Popen(
            [exe, "--extension", str(home)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
        )
        self.lines = queue.Queue()
        threading.Thread(target=self.read, daemon=True).start()
        self.last = 0
        self.rows = []

    def read(self):
        for line in self.process.stdout:
            self.lines.put(line)
        self.lines.put(b'{"type":"error","message":"it stopped"}')

    def ask(self, **request):
        """The rows it answers with; raises with what went wrong."""
        self.last += 1
        line = json.dumps({"id": self.last, **request}) + "\n"
        self.process.stdin.write(line.encode())
        self.process.stdin.flush()
        try:
            reply = json.loads(self.lines.get(timeout=30))
        except queue.Empty:
            raise RuntimeError("no answer in 30 seconds") from None
        if reply["type"] == "error":
            raise RuntimeError(reply["message"])
        self.rows = reply.get("items", [])
        return self.rows

    def search(self, query):
        return self.ask(type="search", query=query)

    def enter(self, title, query=""):
        """Enter on the row with this in its title."""
        for row in self.rows:
            if title in row["title"]:
                return self.ask(type="action", action=row["action"]["id"], query=query)
        raise RuntimeError(f"no row {title!r} among {[row['title'] for row in self.rows]}")


def check(name, run):
    global failed
    try:
        print(f"OK    {name:<34} {run()}")
    except Exception as err:  # each failure is a line of the report
        failed += 1
        print(f"FAIL  {name:<34} {err}")


def first(extension, query):
    for pause in (5, 10, None):
        try:
            rows = extension.search(query)
            break
        except RuntimeError as err:
            # The service is down for a moment: nothing wrong with the extension.
            if pause is None or not re.search(r"answered (429|5\d\d)", str(err)):
                raise
            time.sleep(pause)
    if not rows:
        raise RuntimeError("no rows")
    return rows[0]["title"]


def write_a_note(extension):
    extension.search("Test note")
    extension.enter("Write down", "Test note")
    extension.search("test")
    extension.enter("Test note")
    extension.enter("Done")
    extension.search("test")
    extension.enter("Test note")
    extension.enter("Delete")
    left = [row["title"] for row in extension.search("")]
    if "Test note" in left:
        raise RuntimeError("it is still there after deleting it")
    return "written, ticked, deleted"


def pray(extension):
    # One of its own list needs no connection, any other is looked up.
    extension.search("Stockholm")
    if not any("City: Stockholm" in row["title"] for row in extension.enter("Stockholm")):
        raise RuntimeError("Stockholm did not become the city")
    extension.search("Amman")
    rows = [row["title"] for row in extension.enter("Amman")]
    times = [title.split("  ")[1] for title in rows[:6]]
    # Far from Amman, midnight on this computer's clock may fall once among them.
    back = sum(before > after for before, after in zip(times, times[1:]))
    if len(rows) != 11 or back > 1 or not all(re.fullmatch(r"\d\d:\d\d", time) for time in times):
        raise RuntimeError(f"not today's six times: {rows}")
    extension.enter("Asr: Standard")
    extension.enter("Asr: Hanafi")
    extension.enter("Method: Jordan")
    extension.enter("Umm al-Qura")
    extension.enter("Method: Umm al-Qura")
    extension.enter("Automatic")
    if "Method: Jordan" not in [row["title"] for row in extension.search("")]:
        raise RuntimeError("it did not go back to the method of Amman")
    for query, answer in (("qibla", "161° S"), ("2024-07-08", "1 محرم 1446"), ("2024-02-31", "no such date")):
        if answer not in first(extension, query):
            raise RuntimeError(f"{query} gives {first(extension, query)!r}")
    return f"Fajr {times[0]}, Isha {times[5]}"


for entry in listed["extensions"]:
    home = folder / entry["id"]
    shutil.rmtree(home, ignore_errors=True)
    home.mkdir(parents=True)
    for name, text in entry["files"].items():
        (home / name).write_bytes(text.encode())
    # As the store marks what it installed.
    (home / ".from-store").write_text("\n".join(entry["files"]))
    examples = re.search(r"^examples = (\[.*\])$", entry["files"]["extension.toml"], re.M)
    extension = Extension(home)
    for query in json.loads(examples[1]) if examples else [""]:
        check(f"{entry['id']} {query}".strip(), lambda: first(extension, query))
    if entry["id"] == "notes":
        check("notes, all of it", lambda: write_a_note(extension))
    if entry["id"] == "prayer":
        check("prayer, all of it", lambda: pray(extension))
    extension.process.stdin.close()
    check(f"{entry['id']} closes", lambda: f"exit code {extension.process.wait(5)}")
    extension.process.kill()
    # What it saved, so that the pictures start empty; the prayer times need their city.
    if entry["id"] != "prayer":
        (home / "storage.json").unlink(missing_ok=True)
sys.exit(failed > 0)
