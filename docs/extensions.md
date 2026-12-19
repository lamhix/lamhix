# Writing an extension

An extension adds its own search to Lamhix. You type its keyword and a space, and the
rows below come from it: a dictionary, your team's tickets, a home server, anything you
can write a program for. It can be written in any language the computer can run
(Python, Node, PowerShell, Go, Rust…).

Type `extensions` in Lamhix and press Enter: this opens the extensions folder (on
Windows `%APPDATA%\lamhix\extensions`), with an example in it the first time. Each
folder in it is one extension. Settings › Extensions lists the ones Lamhix found and
any it couldn't load, and why.

## The folder

```
extensions/
  hello/
    extension.toml
    main.py
    main.ps1
```

`extension.toml` says what the extension is and how to start it:

```toml
name = "Hello"                       # shown in Lamhix
description = "Greets you"           # optional, shown under the name
keyword = "hi"                       # one word: typing "hi " opens it
icon = "👋"                           # optional, an emoji
run = ["python3", "main.py"]         # the program and its arguments
run_windows = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "main.ps1"]
```

`run_windows`, `run_macos` and `run_linux` replace `run` on that system. The program
starts in the extension's folder. A keyword that another extension or one of Lamhix's
own searches (`f`, `b`, `p`, `w`, `clip`, `kill`, `port`, `timer`) already uses isn't
loaded.

Lamhix reads the folder again each time it opens, so a change shows the next time you
open it, without restarting.

## Talking to Lamhix

The program reads requests from its standard input and writes replies to its standard
output: one JSON object per line, in UTF-8. Write each reply on one line and flush.
Anything it writes to standard error goes to Lamhix's log, and the last line of it is
shown if the program stops.

As you type, Lamhix sends what comes after the keyword:

```json
{"type": "search", "id": 1, "query": "Sam"}
```

Reply with the rows to show, with the same `id`:

```json
{"type": "items", "id": 1, "items": [
  {"title": "Hello, Sam!", "subtitle": "Enter copies it", "icon": "👋",
   "action": {"type": "copy", "text": "Hello, Sam!"}}
]}
```

Only `title` is required. Lamhix ignores replies to searches that have since changed,
so a slow answer never replaces a newer one.

What Enter does on a row:

| `action` | Enter |
|---|---|
| `{"type": "copy", "text": "…"}` | Copies the text and closes Lamhix (also what a row without an action does, with its title) |
| `{"type": "paste", "text": "…"}` | Pastes the text where you were typing |
| `{"type": "open", "target": "…"}` | Opens a web address, file or folder |
| `{"type": "run", "id": "…"}` | Asks your extension, which answers with new rows or closes Lamhix |

For `run`, Lamhix sends:

```json
{"type": "action", "id": 2, "action": "louder", "query": "Sam"}
```

and the reply is new rows (`items`, as above), `{"type": "close", "id": 2}` to close
Lamhix, or `{"type": "error", "id": 2, "message": "…"}` to show a problem.

## When it runs

The program starts when you type the keyword and stops when the search leaves it or
Lamhix closes. An extension you aren't using costs no memory, and one that hangs or
crashes is ended or reported without taking Lamhix with it. Keep anything you want to
remember between uses in a file in the extension's folder.

The example in a new extensions folder, `hello`, shows all of this in about 40 lines of
Python, with the same in PowerShell for Windows.
