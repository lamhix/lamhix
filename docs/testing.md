# Testing Lamhix

One command runs the checks and writes a report to `target/test-report.md`:

```sh
bash scripts/test/unix/run-all.sh --all   # macOS, Linux
```
```powershell
powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-all.ps1
```

It formats, lints, runs the tests, builds a release, runs every extension of the store, types
the cases of `cases.tsv` into Lamhix with a screenshot of each, then presses keys. On macOS
and Linux it first says what the computer still needs. To have no keys pressed, leave out `--all` there and add
`-SkipInteractive` on Windows.

In the report, look at the ❌ lines first, then the 👀 ones: their results depend on the
computer, so compare the screenshot with what the case says.

The runs start a copy of Lamhix of their own, with its own settings and data, so the one you
use keeps running and nothing of yours changes. Leave the keyboard and mouse alone while keys
are pressed.

## What it needs

- **macOS:** Screen Recording and Accessibility for the app the terminal runs in (System
  Settings, Privacy & Security). macOS 27 calls the second Device Control and Data Access,
  and 27.3 System & App Protection Override.
- **Linux on X11:** `xdotool`, `xclip`, and `maim` or ImageMagick.
- **Linux on Wayland:** `wtype`, `wl-clipboard`, and `grim` or `gnome-screenshot`. Apps can't
  have hotkeys there, so those checks are skipped.
- **Linux, for the checks with windows:** Mousepad, and Tesseract for text from the screen.
- `python3` for the extensions and some of the key presses.

## A new feature comes with its check

In the same pull request, add what fits:

- a unit test beside the code;
- a line in `cases.tsv` (`cases-store.tsv` for extensions of the store): what to type, what
  the window should show, and what the first result must contain;
- a check in the part it belongs to, for Linux and macOS and for Windows. A new part gets a line
  in `parts.tsv`, and begins and ends as the others do;
- a line in `by-hand.tsv` when only a person can judge.

## The scripts

Everything is in `scripts/test/`. What is checked on the screen is split into parts, the same
ones on every system: `unix/run-NAME.sh` for Linux and macOS, `windows/run-NAME.ps1` for
Windows. `parts.tsv` lists them in the order in which they run.

One copy of Lamhix stays open for all the parts. Each of them begins with the usual settings,
and only what is about starting starts Lamhix again. A part can be run by itself too:

```sh
bash scripts/test/unix/run-settings.sh
```
```powershell
powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-settings.ps1
```

| Part | What it checks | Where |
|---|---|---|
| `visual` | The cases, with screenshots in `target/test-shots/` | all |
| `undo` | A deleted clip, a cleared history, a snippet in the settings, a timer, and the list of changes | all |
| `keys` | Pasting, the action panel, completion, pins, script commands, timers, ending a program | all |
| `settings` | Every page, finding a setting, and choosing where Lamhix opens | all |
| `store` | Installing, using and removing an extension, and a link to one | all |
| `clipboard` | Clipboard history; pictures too on macOS, pictures, files and passwords on Windows | all |
| `hotkeys` | Hotkeys and short names; text typed in the wrong layout on Windows | all |
| `expand` | Snippet keywords typed in another window | Windows |
| `windows` | Switching to windows, workspaces, snippets as you type, text from the screen, quitting an app | Linux |
| `workspace` | Workspaces | Windows |
| `places` | Placing windows: by name, by hotkey, on the grid and with the mouse | all |
| `screentext` | Text from the screen | Windows |
| `apps` | Quit, restart, force quit and uninstall, on an app it makes | Windows |
| `convert` | Converting files: from a terminal, copied and selected files in the window, a size to stay under, stopping. Gets FFmpeg | all |
| `ai` | Questions, chats, commands on selected text, Claude Code, and two AIs together. The answers are made up by `ai.py`: no account, nothing sent. Needs Python | all |
| `do` | In your own words: the steps a made-up AI makes of it, shown before they are done, settings and hotkeys, a page, an app at a place, taking it back, its own model, and that no key is sent. Needs Python | all |
| `transfer` | Export and import of the settings | Windows |
| `devices` | Two computers, with two copies on this one | all |
| `welcome` | The welcome tour, and what's new after an update | all |
| `restart` | What stays when Lamhix starts again: the chats, and an old extension that is updated | all |
| `installer` | The installer: its pages, an update while Lamhix runs, and uninstalling. Needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) | Windows |

| Beside them | |
|---|---|
| `unix/check-tools.sh` | What the computer still needs |
| `unix/check-disk-image.sh` | On macOS: what is in the disk image, and that its window finds the picture |
| `unix/run-by-hand.sh` | Before a release: asks through what only a person can judge (`by-hand.tsv`), and goes on where you stopped |
| `unix/store.py` | Every extension of the store, without the window (on Windows too) |
| `linux/run.sh` | The archive of a release on eight distributions and their desktops, in Docker, and on Hyprland and Omarchy in a virtual computer, from Linux, macOS or Windows: a table in `target/test-linux/report.md`. `PARTS="keys ai"` runs only those |
| `linux/run-get.sh` | The line that installs Lamhix, on every distribution: that it installs, updates and removes, and refuses a release that isn't signed or was changed, in Docker |
| `linux/run-package.sh` | The package for Arch: that it builds from an archive, installs, asks for what it needs and leaves nothing when it is removed, in Docker |

## Writing key-press checks

- Never send keys to whatever window is in front: check first that it is the one you mean.
  The helpers in `common.sh` and `common.ps1` do, and stop the run otherwise.
- Don't start Lamhix again to change something: it reads the settings, the scripts and the
  extensions each time it opens. `set_setting` and `Set-Setting` change one line.
- Wait for what the log says, not for a fixed time, where the log says it.
- On Windows, `SendKeys` types letters without a key code, so a shortcut with a letter has to
  be sent with `keybd_event`.
- On macOS, send several keys in one `osascript`; one for each key arrives late.

## The updater

`LAMHIX_UPDATE_API` points Lamhix at a stand-in server that has `releases/latest`, the files,
`SHA256SUMS` and its signature. It must install only a newer release whose signature and
checksums are right. The welcome tour shows in a test copy with `LAMHIX_WELCOME=1`.
