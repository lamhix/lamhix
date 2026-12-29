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
- a key-press check, for Windows and for macOS and Linux;
- a line in `by-hand.tsv` when only a person can judge.

## The scripts

Everything is in `scripts/test/`. Each script says at its top what it does and can be run by
itself.

| macOS and Linux | |
|---|---|
| `unix/check-tools.sh` | What the computer still needs |
| `unix/run-visual.sh` | The cases, with screenshots in `target/test-shots/` |
| `unix/run-interactive.sh` | Pasting, the action panel, settings, script commands, the store, links, timers |
| `unix/run-features.sh` | Clipboard history, hotkeys, short names, ending a program, imports, the welcome tour, copying between two computers |
| `unix/run-ai.sh` | Questions, commands on selected text and Claude Code, with made-up answers from `ai.py`: no account, nothing sent |
| `unix/run-windows.sh` | On Linux: switching to windows and moving them, workspaces, snippets as you type, text from the screen, quitting an app |
| `unix/run-places.sh` | Placing windows: by name, by hotkey, on the grid, with the mouse, full screen, another desktop |
| `unix/run-undo.sh` | Undo: a deleted clip, a cleared history, a snippet in the settings, a timer, and the list of changes |
| `unix/run-tasks.sh` | Scheduled tasks: what a made-up AI works out from a text with a mistake in it, a script, a reminder and a question at their time, pause, change, delete, and what was missed |
| `unix/run-settings.sh` | Settings in your own words: what a made-up AI makes of them, shown before it is done, one or several, hotkeys that change hands, taking it back, and that no key is sent |
| `unix/run-convert.sh` | Converting files: every kind from a terminal, copied and selected files in the window, a size to stay under, stopping. Gets FFmpeg |
| `unix/check-disk-image.sh` | On macOS: what is in the disk image, and that its window finds the picture |
| `unix/run-by-hand.sh` | Before a release: asks through what only a person can judge (`by-hand.tsv`), and goes on where you stopped |
| `unix/store.py` | Every extension of the store, without the window (on Windows too) |
| `linux/run-get.sh` | The line that installs Lamhix, on every distribution: that it installs, updates and removes, and refuses a release that isn't signed or was changed, in Docker |
| `linux/run-package.sh` | The package for Arch: that it builds from an archive, installs, asks for what it needs and leaves nothing when it is removed, in Docker |
| `linux/run.sh` | The archive of a release on eight distributions and their desktops, in Docker, and on Hyprland and Omarchy in a virtual computer, from Linux, macOS or Windows: a table in `target/test-linux/report.md` |

| Windows | |
|---|---|
| `windows/run-visual.ps1` | The cases, with screenshots |
| `windows/run-interactive.ps1` | Pasting, window layouts, the action panel, settings, script commands, the store, links, timers |
| `windows/run-ai.ps1` | Questions, commands on selected text and Claude Code, with made-up answers from `ai.py`. Needs Python |
| `windows/run-windows.ps1` | Placing windows: by name, by hotkey, on the grid, with the mouse, a gap, and all of it in the settings |
| `windows/run-undo.ps1` | Undo: a deleted clip, a cleared history, a snippet in the settings, a timer, and the list of changes |
| `windows/run-tasks.ps1` | Scheduled tasks: what a made-up AI works out from a text with a mistake in it, a script, a reminder and a question at their time, pause, change, delete, and what was missed |
| `windows/run-settings.ps1` | Settings in your own words: what a made-up AI makes of them, shown before it is done, one or several, hotkeys that change hands, taking it back, and that no key is sent |
| `windows/run-convert.ps1` | Converting files: every kind from a terminal, copied and selected files in the window, a size to stay under, stopping. Gets FFmpeg |
| `windows/run-clipboard.ps1` | Clipboard history with images and files |
| `windows/run-hotkeys.ps1` | Hotkeys, short names, and text typed in the wrong layout |
| `windows/run-devices.ps1` | Copying between computers, with two copies on this one |
| `windows/run-transfer.ps1` | Export and import of the settings |
| `windows/run-welcome.ps1` | The welcome tour |
| `windows/run-workspace.ps1` | Workspaces |
| `windows/run-screentext.ps1` | Text from the screen |
| `windows/run-expand.ps1` | Snippet keywords typed in another window |
| `windows/run-apps.ps1` | Quit, restart, force quit and uninstall, on an app it makes |
| `windows/run-installer.ps1` | The installer: its pages, an update while Lamhix runs, and uninstalling. Needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) |

## Writing key-press checks

- Never send keys to whatever window is in front: check first that it is the one you mean.
  The helpers in `common.sh` and `capture.ps1` do, and stop the run otherwise.
- After stopping Lamhix, wait a second before starting it again, or the new copy finds the
  old one still there and hands over to it.
- On Windows, `SendKeys` types letters without a key code, so a shortcut with a letter has to
  be sent with `keybd_event`.
- On macOS, send several keys in one `osascript`; one for each key arrives late.

## The updater

`LAMHIX_UPDATE_API` points Lamhix at a stand-in server that has `releases/latest`, the files,
`SHA256SUMS` and its signature. It must install only a newer release whose signature and
checksums are right. The welcome tour shows in a test copy with `LAMHIX_WELCOME=1`.
