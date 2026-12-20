<img src="assets/lamhix-128.png" width="96" alt="Lamhix icon">

# Lamhix

A fast, native launcher for Windows, macOS and Linux, built in Rust with [GPUI](https://github.com/zed-industries/gpui).

![Lamhix on Windows](docs/screenshot-windows.png)

**Status:** early prototype: apps, commands, files, bookmarks, recent projects, clipboard,
snippets, text tools, maths, currency, prayer times, timers, processes and window layouts.

| Measured with `lamhix bench` on Windows 11 (release build) | |
|---|---|
| Hotkey to first frame (window already running) | **8-10 ms** |
| First open after starting | about 400 ms |
| Building the results for a search | 0.1-0.2 ms |
| Memory while open (working set, committed) | about 86 MB, 82 MB (an empty GPUI window alone: 58 MB); Task Manager shows about 10 MB |
| Memory while waiting in the background | under 2 MB: 30 s after hiding, Lamhix hands its pages back to Windows, and the next open is still about 10 ms |
| Apps found (Start menu, Store, Steam, system tools) | 205 in 350 ms, then cached |

CI runs the same bench on Windows, macOS and Linux on every push and shows it in the run's
summary (macOS: 2.4 ms to open again). Run it yourself with `lamhix bench out.json`.

## Install

Each release has a Windows installer (per user, no administrator rights), a macOS disk image
and a Linux archive:

- **Windows:** run `lamhix-…-windows-x64-setup.exe`. It starts Lamhix when you sign in unless
  you untick that; press Alt+Space.
- **macOS:** open the `.dmg` and drag Lamhix to Applications. It is not notarized yet, so open
  it the first time with right-click > Open.
- **Linux:** unpack the `.tar.gz` and run `./install.sh` (to `~/.local/bin`, with a menu entry;
  `./install.sh --uninstall` removes it).

A tag such as `v0.1.0` builds them all (`.github/workflows/release.yml`) and drafts the release;
publishing the draft is what makes it an update.

### Updates

A copy installed from a release keeps itself up to date: a minute after it starts and every
six hours it asks GitHub for the latest published release, downloads this system's file,
checks it against the release's `SHA256SUMS`, and once the launcher is hidden and no timer
is running, puts it in place and starts again ("Lamhix is up to date" says it worked).
**Check for Updates** in Lamhix, or `lamhix update` in a terminal, does it now.
`auto_update = false` in settings (Settings > General > Update automatically) leaves it to
those two. A copy built from source only tells you a new version is out.

While the repository is private, Lamhix needs a token to see its releases: `GITHUB_TOKEN`
or `GH_TOKEN`, or the GitHub CLI's login (`gh auth login`), which it finds on its own.
On macOS the app is signed ad hoc for now, so after an update macOS may ask again for
Accessibility (needed for pasting snippets): remove Lamhix there and add it back.

### The first open

A new install opens on a short welcome tour: the hotkey, Accessibility on macOS (with its
live state), searching, snippets and the rest, each with examples to try (a click types one
in; "Back to the tour" in the footer returns). **Welcome Tour** in Lamhix shows it again.
Someone who used Lamhix before it had a tour doesn't get it; after an update Lamhix shows
only the "What's new" part of that release's notes, and nothing for a release that only
fixes things. What was seen is kept in `welcome.json` in Lamhix's data folder.

Release notes for that: a `## What's new` heading, then one line per change, each starting
with its gist in bold (`- **Faster file search.** …`).

## Try it

```sh
cargo run --release -p lamhix               # start and show the launcher
cargo run --release -p lamhix -- --hidden   # start in the background (what autostart uses)
lamhix toggle                               # show/hide the running copy (also: show, hide)
lamhix search "5 km to mi"                  # show it with text already typed
lamhix autostart on                         # start at login (off, or no argument to check)
lamhix update                               # install the latest release now
```

Starting Lamhix again shows the copy that is already running. On Wayland, bind `lamhix toggle`
to a key in your compositor.

| Key | Action |
|---|---|
| Alt+Space (Option+Space on macOS) | Show / hide |
| ↑ ↓, Ctrl+N / Ctrl+P, Tab | Move selection |
| Enter, click | Open the selected app |
| Alt+1 … Alt+9 | Open one of the first nine results |
| Ctrl+K (Cmd+K) | More actions: show in folder, copy path, pin to top, close window… |
| Ctrl+R (Cmd+R) | Rescan installed apps |
| Esc | Close |
| Ctrl+Q (Cmd+Q) | Quit Lamhix |

Type more than app names:

| Type | Get |
|---|---|
| `(2^10 + 24) * 3`, `sqrt(2)`, `2*pi` | The answer on top; Enter copies it |
| `5 km to mi`, `72 f in c`, `1.5 gb to mb`, `90 min to h` | Unit conversion |
| `ؤاقخةث`, `срщьу` | Chrome: what you typed with the wrong keyboard layout on (Arabic, Russian, Greek) |
| `إعدادات`, `حاسبة` | Settings, Calculator: Arabic words for apps |
| `٣ × ٤`, `٥ km الى m` | Arabic digits and words work in maths too |
| `lock`, `sleep`, `restart`, `قفل`, `إطفاء` | System commands (restart, shut down, sign out and emptying the bin ask for a second Enter) |
| `volume up`, `mute`, `dark mode`, `الوضع الليلي` | Sound and light / dark appearance |
| `yt lofi`, `gh gpui`, `wiki rust`, `maps cafe`, `g …`, `ddg …` | Search that site; any query ends with a web search row |
| `github.com/lamhix`, `localhost:3000` | Open the address |
| `tr hello`, `ترجم مرحبا` | Google Translate into Arabic / English |
| `#ff8800`, `rgb(…)`, `hsl(…)` | The colour in every format, with a swatch |
| `uuid`, `password 24`, `ip` | Generate or look up, Enter copies |
| `b64 text`, `b64d …`, `urlencode …`, `urldecode …` | Encode and decode |
| `json {…}`, `sha256 …`, `hash …`, `case my text`, `count …` | Format JSON, hash, change case (camel, snake, kebab…), count. Typed alone, they use the last copied text |
| `now`, `1700000000`, `time in tokyo`, `الوقت في دبي`, `days until 2027-01-01` | Time answers |
| `:fire`, `:thumbsup`, `:قلب` | Emoji, Enter pastes it where you were typing |
| `clip ` (or `حافظة `) | Clipboard history: the last 200 texts you copied, Enter pastes (Windows; opt-in elsewhere) |
| `f invoice` | Files and folders in your home folder |
| `github`, `b rust` | Browser bookmarks (Chrome, Brave, Edge, Vivaldi, Chromium) |
| `p lamhix` | Folders recently opened in VS Code, Cursor, VSCodium, Windsurf or Zed; Enter opens it there |
| `kill chrome`, `port 3000` | End a program (all its processes), or whatever listens on a port; Enter twice |
| `100 usd to jod`, `50 دينار بالدولار` | Currency conversion with daily rates |
| `prayer`, `مواعيد الصلاة`, `qibla`, `hijri` | Prayer times (next one marked), Qibla direction, Hijri date (an extension: turn it on in settings) |
| `timer 25m tea`, `مؤقت ١٠ دقائق` | A timer with a notification; `timer` lists and cancels |
| `left half`, `center third`, `نص يمين`, `تكبير` | Move the window you were in (Windows for now) |
| `bluetooth`, `display`, `wifi` | Open that page of the system settings |
| Your snippets, `;` | Saved text pasted where you were typing, with `{date}`, `{clipboard}`… |
| `extensions`, then `hi Sam` | Your own extensions: the folder, with an example that greets you |
| `;sig` in any app (Windows, macOS) | Turns into the snippet called sig as you type, no launcher needed |
| `w ` | Switch to an open window (Windows for now) |
| Your aliases | Whatever you mapped them to in settings |
| `jira 123` (an alias with `{query}`) | A quicklink: the address with what you typed in place of `{query}` |

**Settings** open inside the launcher: the gear at the right of the search field, Ctrl+,
(Cmd+, on macOS), or **Settings…** in the tray menu. General (hotkey, start at login, web
search, light or dark theme or the system's, accent colour), Clipboard, Snippets, Aliases and Extensions; every change applies at once.

**Script commands:** any script (PowerShell, Python, shell, Node…) in the `scripts` folder
beside your settings becomes a command. See [Script commands](#script-commands) below.

Right-click a result (or Ctrl+K / Cmd+K) for its other actions: show in folder, copy,
pin to top…

**Extensions** are features you turn on only if you want them. The first is Prayer Times
(times, Qibla, Hijri date, with your city and calculation method). You can also write
your own in any language and drop it in the `extensions` folder: its keyword, a space,
and the rows come from your program. It runs only while you use it. See
[Writing an extension](docs/extensions.md).

Everything is kept in `settings.toml` in your config folder (`%APPDATA%\lamhix`,
`~/Library/Application Support/lamhix`, `~/.config/lamhix`), which you can also edit by hand;
the screen keeps your comments:

```toml
hotkey = "Alt+Space"          # or "Ctrl+Shift+K", "Super+Space"
search_engine = "google"      # ddg, bing, brave, kagi
clipboard_history = true      # default: on for Windows only
[aliases]
gh = "https://github.com/notifications"
dl = "~/Downloads"
jira = "https://example.atlassian.net/browse/{query}"   # "jira 123"
[extensions]
prayer = true
```

Apps you open often rise to the top (frecency, stored in your data folder under `lamhix/frecency.json`).

On Windows a tray icon (in the ^ overflow at first) toggles the launcher and has a
**Start with Windows** option, off by default.

## Script commands

A script is a small file of commands the computer runs in order. Put one in Lamhix's
`scripts` folder and it becomes a command: type its name, press Enter, and it runs. Use it
for anything you repeat: open the same apps every morning, copy today's date in your format,
look up your IP address.

### Adding one

1. In Lamhix, type `scripts` and pick **Open Script Commands Folder** (or Settings ›
   Extensions › Script commands). The folder is `scripts` beside `settings.toml`:
   `%APPDATA%\lamhix\scripts`, `~/Library/Application Support/lamhix/scripts` or
   `~/.config/lamhix/scripts`. The first time it is made with two examples.
2. Make a file there, for example `date.ps1` on Windows (in Notepad, set *Save as type* to
   *All files* so it isn't saved as `date.ps1.txt`) or `date.sh` on macOS and Linux:

   ```powershell
   # @lamhix.title Copy Today's Date
   # @lamhix.icon 📅
   # @lamhix.output copy
   Get-Date -Format "yyyy-MM-dd"
   ```

   ```sh
   #!/usr/bin/env bash
   # @lamhix.title Copy Today's Date
   # @lamhix.icon 📅
   # @lamhix.output copy
   date +%F
   ```

3. Open Lamhix and type `date`: Enter copies today's date. New and changed scripts show up
   the next time Lamhix opens, with no restart.

### The header lines

The comment lines at the top tell Lamhix how to show the script. Only `title` is required;
a file without it is ignored, so helper files can share the folder. Any comment style works
(`#`, `//`, `--`, `::`, `REM`, `'`), and only the first 40 lines are read.

| Line | What it does | Example |
|---|---|---|
| `@lamhix.title` | **Required.** The command's name in the results. | `Copy Today's Date` |
| `@lamhix.description` | A line under the title. | `Copies the date as 2026-12-19` |
| `@lamhix.icon` | An emoji shown at the start of the row. Without it the row shows `›_`. | `📅` |
| `@lamhix.keywords` | More names to find it by, separated by commas. The first one is also the name you type before an argument. | `today, date` |
| `@lamhix.argument` | The script takes text: type its name, a space and the text (`hello Sam`). The text is the script's first argument and is also in the `LAMHIX_ARGUMENT` environment variable. Picking it without text fills in its name, ready for the text. The value is a name for that text. | `Name` |
| `@lamhix.output` | What happens to what the script prints. `silent` (the default) just runs it and closes Lamhix. `show` shows each printed line as a row, and Enter copies one. `copy` puts it on the clipboard with a notification. `paste` pastes it where you were typing. | `copy` |

An example that takes text and shows its output: type `hello Sam` and Lamhix shows
"Hello, Sam!".

```powershell
# @lamhix.title Say Hello
# @lamhix.icon 👋
# @lamhix.argument Name
# @lamhix.output show
# @lamhix.keywords hello
param([string]$Name = "there")
"Hello, $Name!"
```

### Languages

| File | Runs with |
|---|---|
| `.ps1` | Windows PowerShell (output in UTF-8, so Arabic and emoji come through); `pwsh` on macOS and Linux |
| `.bat`, `.cmd` | `cmd` (Windows) |
| `.py` | `python` (Windows), `python3` |
| `.js`, `.mjs` | `node` |
| `.rb` | `ruby` |
| `.sh`, `.bash`, `.zsh` | `bash` / `zsh` (macOS, Linux) |
| `.exe`, or a file with no extension marked executable | run directly |

Scripts run in the background in their own folder, with no console window. If one fails,
its first error line is shown as a row (`show`) or in a notification. More ideas are in
[docs/script-commands.md](docs/script-commands.md).

## Layout

- `crates/lamhix-core`: no UI. App discovery (`shell:AppsFolder` on Windows, `.app` on macOS,
  XDG `.desktop` on Linux), icons with a disk cache, fuzzy ranking (nucleo) and frecency,
  keyboard-layout and Arabic query variants (`layouts.rs`), and every other source of results:
  calculator, commands, web, tools, emoji, clipboard, windows, settings. `results.rs` puts them
  together into `Item`s.
  `cargo run -p lamhix-core --example list_apps -- --all` shows what it finds.
- `crates/lamhix`: the GPUI app. Window, text input, global hotkey, `lamhix toggle` socket,
  tray icon and the native bits GPUI doesn't expose yet (`native.rs`).

## Notes

- On Windows, a deep checkout path can exceed MAX_PATH during the build. Fix it by setting `CARGO_TARGET_DIR` to a short path.
- Wayland has no global hotkey API for normal apps: bind `lamhix toggle` in your compositor.
- The window is kept alive and hidden on Windows and macOS. Linux still recreates it on each
  show. Only Windows has a tray icon so far. Icons: shell on Windows, the bundle's `.icns` on
  macOS, the icon theme on Linux.

## License

GPL-3.0-or-later
