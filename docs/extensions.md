# Writing an extension

An extension adds its own search to Lamhix. You type its keyword and a space, and the
rows below come from it: a dictionary, your team's tickets, the weather, anything you can
write a few lines of code for.

There are two kinds:

- **JavaScript** (or TypeScript), which Lamhix runs itself. One file works on Windows,
  macOS and Linux with nothing to install, and it is kept away from the computer: it can't
  open files or start programs, and fetches only from the sites it names. Start with this
  one.
- **[A program in any language](#a-program-in-any-language)**, which can do whatever you
  can. For something of your own that needs your files or other programs.

To add one that is already there, type `store` and a space: [the store](#the-store).

Type `extensions folder` in Lamhix and press Enter: this opens the extensions folder (on
Windows `%APPDATA%\lamhix\extensions`), with an example in it the first time. Each
folder in it is one extension. Settings › Extensions lists the ones Lamhix found and
any it couldn't load, and why.

## The folder

```
extensions/
  hello/
    extension.toml
    main.js
    lamhix.d.ts      # optional: lets your editor complete and check the code
```

`extension.toml` says what the extension is:

```toml
name = "Hello"                       # shown in Lamhix
description = "Greets you"           # optional, shown under the name
keyword = "hi"                       # one word: typing "hi " opens it
also = ["hello", "مرحبا"]            # optional, other words that open it
icon = "👋"                           # optional, an emoji
main = "main.js"
sites = ["api.example.com"]          # optional: where it may fetch from
delay_ms = 250                       # optional: ask only when typing pauses this long
```

A keyword that another extension or one of Lamhix's own searches (`f`, `b`, `p`, `w`,
`clip`, `kill`, `port`, `timer`) already uses isn't loaded.

Changes to the code show the next time you type the keyword, and changes to
`extension.toml` the next time you open Lamhix. No restart is needed.

## The code

`main.js` exports a function `search`. It gets what was typed after the keyword and
returns the rows to show, now or later (it may be `async`):

```js
export async function search(query) {
  if (!query) return [];
  const answer = await fetch(`https://api.example.com/find?q=${encodeURIComponent(query)}`);
  if (!answer.ok) throw new Error(`the service answered ${answer.status}`);
  const found = await answer.json();
  return found.map((entry) => ({
    title: entry.word,
    subtitle: entry.meaning,
    icon: "📖",
    action: { type: "copy", text: entry.meaning },
  }));
}
```

Only `title` is required. If you type on before the answer is there, the old answer is
dropped. An error you throw is shown in the list, with the line it came from.

What Enter does on a row:

| `action` | Enter |
|---|---|
| `{ type: "copy", text: "…" }` | Copies the text and closes Lamhix (also what a row without an action does, with its title) |
| `{ type: "paste", text: "…" }` | Pastes the text where you were typing |
| `{ type: "open", target: "…" }` | Opens a web address |
| `{ type: "run", id: "…" }` | Calls your `action` |

For `run`, export a function `action`. It gets the row's `id` and what was typed. The rows
it returns replace the old ones; when it returns nothing, Lamhix closes:

```js
export function action(id, query) {
  if (id === "forget") lamhix.storage.remove("words");
}
```

### What it can use

The JavaScript language itself, up to ES2023 and more, and these:

| | |
|---|---|
| `fetch(url, { method, headers, body })` | Asks one of your `sites`, over https. The answer has `ok`, `status`, `url`, `headers.get(name)`, `text()` and `json()`. A redirect is followed only to one of your sites, `body` is text, and an answer may have up to 5 MB |
| `lamhix.storage` | Remembers things between uses: `get(key)`, `set(key, value)` with anything JSON can hold, `remove(key)`, `keys()`. Up to 1 MB, in `storage.json` in the extension's folder |
| `setTimeout`, `clearTimeout` | As in a browser |
| `console.log` | Writes to Lamhix's log |

It isn't a browser or Node: there is no `window`, `require`, `URL` or `Intl`, and `main.js`
can't import other files (a bundler puts them into one, see below).

An extension may use up to 64 MB of memory and work for 3 seconds without a pause (waiting
for an answer doesn't count). One that goes past that, or that waits for something that
never comes, is stopped, and Lamhix says why.

If your extension asks a service on the internet, set `delay_ms` to about 250. Otherwise
the service is asked again for every letter.

### In TypeScript

`lamhix.d.ts`, in the `hello` example, describes all of the above. With it beside your code:

```ts
/// <reference path="./lamhix.d.ts" />

export const search: Lamhix.Search = async (query) => [{ title: `Hello, ${query}!` }];
```

Lamhix runs JavaScript, so turn it into that. This also puts everything it imports into the
one file:

```sh
npx esbuild main.ts --bundle --format=esm --outfile=main.js --watch
```

In plain JavaScript, `// @ts-check` at the top gives you the same help in VS Code, as the
example shows.

## A program in any language

Instead of `main`, say how to start your program, in Python, Node, PowerShell, Go, Rust or
anything else the computer can run:

```toml
name = "Hello"
keyword = "hi"
run = ["python3", "main.py"]         # the program and its arguments
run_windows = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "main.ps1"]
```

`run_windows`, `run_macos` and `run_linux` replace `run` on that system. The program
starts in the extension's folder, and nothing holds it back: it can do whatever you can on
the computer. Only add one from someone you trust.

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

Rows and actions are the ones above, and `open` can also open a file or folder. For `run`,
Lamhix sends:

```json
{"type": "action", "id": 2, "action": "louder", "query": "Sam"}
```

and the reply is new rows (`items`, as above), `{"type": "close", "id": 2}` to close
Lamhix, or `{"type": "error", "id": 2, "message": "…"}` to show a problem.

All of it in Python:

```python
import json, sys

for line in sys.stdin:
    request = json.loads(line)
    greeting = f"Hello, {request['query'] or 'there'}!"
    if request.get("action") == "louder":
        greeting = greeting.upper()
    items = [
        {"title": greeting},
        {"title": "Say it louder", "action": {"type": "run", "id": "louder"}},
    ]
    print(json.dumps({"type": "items", "id": request["id"], "items": items}), flush=True)
```

## The store

`store` and a space in Lamhix lists extensions to add. Enter installs one, and it works at
once; Ctrl+K (Cmd+K) removes it, and what it saved is kept in case it comes back. Before
you install one, its row says which sites it goes to.

They live in the [`extensions`](../extensions) folder of this repository and come with
Lamhix. All are TypeScript that Lamhix runs itself, kept away from your files, and each is
read before it is taken in. To offer yours:

1. Make a folder in `extensions` with `extension.toml` and `main.ts`. The folder's name is
   its id. `description` is short and without a full stop, and `version` starts at 1 and
   goes up with every change.
2. In `extensions`, run `npm install` once, then `npm run build`: it checks the types and
   makes `main.js`. Don't change `main.js` by hand.
3. Add the id to the list in `crates/lamhix-core/src/store.rs`, run
   `cargo test -p lamhix-core store`, and open a pull request.

What is taken in needs no account, key or tracking, names only the sites it needs, and
leaves out code that can't be read. When a new version of Lamhix brings a new version of
one you have, it is updated by itself, unless it goes to a site that the one you agreed to
didn't: then the store shows **Update** and waits for you.

## When it runs

Either kind starts when you type the keyword and stops when the search leaves it or
Lamhix closes. An extension you aren't using costs no memory, and one that hangs or
crashes is ended or reported without taking Lamhix with it. A program that wants to
remember something between uses can keep a file in the extension's folder.
