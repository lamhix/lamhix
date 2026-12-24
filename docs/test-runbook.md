# Test runbook

Every check Lamhix has been through, in the order to run them, with what passed on
Windows 11 as the reference. On a new machine (macOS, Linux) run the same steps and compare;
nothing here needs to be worked out again. `docs/testing.md` is the shorter checklist for
someone trying a build by hand.

**The short way:** one command runs everything below (format, clippy, tests, release build,
the visual cases and the key presses) and writes `target/test-report.md` with ✅ / ❌ for
each step and case:

```sh
bash scripts/test/unix/run-all.sh --all   # macOS, Linux
```
```powershell
powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-all.ps1
```

On macOS and Linux it first says what the computer still needs. `--all` also presses keys
and then goes through what only a person can judge, one question at a time; it ends with one
file to send. `--interactive` leaves the questions out, and without either no key is pressed.

**A new feature comes with its check**, in the same piece of work: a line in `cases.tsv` (or
`cases-store.tsv`), a key-press check for Windows and one for macOS and Linux, or a line in
`by-hand.tsv` when only a person can judge. The examples in an extension's `extension.toml`
are tried without adding anything.

Read the report's ❌ lines first, then the 👀 cases (results that depend on the machine,
judged from their screenshots), then the by-hand list in section 6.

Scripts live in `scripts/test/`:

| File | What it is |
|---|---|
| `cases.tsv` | Every visual case: id, what to type, what the window should show, and what the first result must contain (checked automatically from the log) |
| `cases-store.tsv` | More of them, with the extensions of the store installed |
| `by-hand.tsv` | What only a person can judge, with what should happen |
| `settings.toml` | Settings for test runs (two snippets, clipboard history and the prayer extension on); each run copies it to `target/test-settings.toml` and points `LAMHIX_SETTINGS` there, so your own settings and this file stay untouched |
| `scripts/` | A test script command (`greet.ps1` on Windows, `greet.sh` elsewhere), copied to `target/scripts` beside the settings copy |
| `windows/run-all.ps1`, `unix/run-all.sh` | Everything in one go, with a report |
| `windows/run-visual.ps1` | Types each case into Lamhix and saves a screenshot of the window |
| `windows/run-interactive.ps1` | Paste, window layouts, close from the action panel, timer, pin and unpin, the settings screen, installing, using and removing an extension of the store, checked automatically |
| `unix/check-tools.sh` | What this computer still needs for the runs, and how to get it |
| `unix/store.py` | Runs every extension of the store in the real Lamhix, without its window (on Windows too) |
| `unix/run-by-hand.sh` | Asks through `by-hand.tsv` and writes the answers down; goes on where you stopped |
| `unix/run-visual.sh` | The visual run on macOS and Linux |
| `windows/run-hotkeys.ps1` | Hotkeys and short names: set from the action panel and the settings, used in another window, turned down when taken; text typed in the wrong layout fixed in place (`-Part hotkeys` or `-Part fix` for one half) |
| `windows/run-screentext.ps1` | Copy text from the screen: drags over a window with English, Arabic and both in one line, checks what was copied, and that Esc cancels |
| `windows/run-transfer.ps1` | Export Settings, then Import Settings on a copy with other settings: what comes along, what stays, and the backup |
| `windows/run-apps.ps1` | Quit completely, Restart, Force quit and Uninstall, on an app it makes: one that stays in the background and one that asks about unsaved work. Needs a normal terminal, as it adds a Start menu entry for a minute |
| `windows/run-workspace.ps1` | Workspaces: saves the open windows, brings back two folders and Calculator after closing, moving and minimising them, then renames and deletes the workspace |
| `windows/run-clipboard.ps1` | Clipboard history with an image and files: kept, previewed, put back, pinned, deleted from the disk too |
| `windows/run-devices.ps1` | Copying between computers, with two copies on this one that talk over 127.0.0.1: a wrong and a right code, text and images arriving in their own list, pasting them with the clipboard left alone, files fetched when they are pasted, stopping that and going on after a break, what must not be sent, delivery after a restart, pausing and removing |
| `windows/run-expand.ps1` | Snippet keywords typed in another window (`;sig` turns into the snippet), with `expand-typing.cs` doing the typing |
| `unix/run-interactive.sh` | The key-press checks on macOS and Linux |
| `unix/run-features.sh` | More of them: copying an answer, clipboard history, short names, hotkeys, ending a program, an extension brought up to date, the welcome tour, and copying between two computers with two copies of Lamhix |

The runners start the release build as a separate copy (`LAMHIX_INSTANCE=test`: its own
single-instance socket and its own data folder, `lamhix-test`, for pins, usage and clipboard
history) with the test settings, so the Lamhix you use keeps running and its data stays
untouched. The copy can't take your hotkey; the scripts drive it with `lamhix search …`
instead.

## 1. Static checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p lamhix-core
cargo test -p lamhix-link
cargo test -p lamhix
```

The core also lints clean for the other two platforms from any machine:

```sh
cargo clippy -p lamhix-core --all-targets --target aarch64-apple-darwin -- -D warnings
cargo clippy -p lamhix-core --all-targets --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy -p lamhix-core --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

CI (`.github/workflows`) runs the core tests and a release build of the app on all three;
the last run was green everywhere, macOS included.

## 2. Build

```sh
cargo build --release -p lamhix
```

On macOS GPUI compiles its Metal shaders with Xcode's `metal` tool, so the plain build needs
Xcode selected (`sudo xcode-select -s /Applications/Xcode.app`) with its licence accepted
(`sudo xcodebuild -license`); the Command Line Tools alone have no `metal`. Without that,
build the shaders at run time instead; the window looks the same:

```sh
cargo build --release -p lamhix --features gpui_platform/runtime_shaders
```

`run-all.sh` switches to this by itself when `xcrun -f metal` fails. GPUI also needs a recent
stable Rust (1.97 was too old for it in December 2026; `rustup update stable`).

Rebuild before every run: the runners use `target/release/lamhix` (or
`$CARGO_TARGET_DIR/release/lamhix`), and an old binary gives confusing results.

## 3. Visual run

Windows:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-visual.ps1
```

macOS and Linux:

```sh
bash scripts/test/unix/run-visual.sh
```

- macOS: allow **Screen Recording** for your terminal (System Settings, Privacy & Security).
- Linux X11: install `maim` or ImageMagick (`import`). Wayland hides window positions, so
  `grim` (wlroots) or `gnome-screenshot` captures the whole screen instead.
- The screenshots, `expectations.txt` and `lamhix.log` land in `target/test-shots/`.

Go through the screenshots with `expectations.txt` beside them. To see them all at once
(needs ffmpeg; numbers follow the order in `cases.tsv`):

```sh
cd target/test-shots && mkdir -p sheet && i=0
for id in $(grep -v '^#' ../../scripts/test/cases.tsv | cut -f1); do
  i=$((i+1)); cp "$id.png" "sheet/$(printf %03d $i).png"; done
ffmpeg -i sheet/%03d.png -vf "scale=490:-1,tile=3x4:padding=6" sheet/page%d.png
```

What the Windows run showed, for comparison (all 49 cases as expected):

- Apps: `vsc` → Visual Studio Code, `frfx` → Firefox, `لاقشرث` → Brave, `بهقثبخء` →
  Firefox, `إعدادات` → Settings. Cases for apps you don't have simply show other results.
- Maths: `(2^10 + 24) * 3` → 3,144; `-2^2` → -4; `5 km to mi` → 3.106855961 mi;
  `72 f in c` → 22.22222222 °C; `٣ × ٤` → 12.
- Currency: `100 usd to jod` → 70.9 JOD; `50 eur in try` → 2,757.41 TRY (rates of the day).
- Commands: `lock` → Lock Screen; `إطفاء` → Shut Down; `restart` → Restart; `left half`,
  `نص يمين` → layout commands; `bluetooth` → Bluetooth settings page.
- Web: `yt lofi`, `github.com`, `tr hello`, and `rust gpui` ending with a Google row.
- Tools: colour rows with a swatch, UUID, 24-character password, local IP, `aGVsbG8=`,
  time in Tokyo and Dubai, `1700000000` → 14 or 15 November 2023 in local time and 2023-11-14T22:13:20Z,
  `days until 2027-01-01` → 16 days (on 16 December 2026).
- Prayer: six times for the city guessed from the time zone, `qibla` → a bearing in degrees,
  `hijri` → 6 Rajab 1448 on 16 December 2026.
- Timers, emoji (`:fire` → Fire first), snippets (`;` lists sig and stamp; `sig` puts the
  snippet first), modes with their chip (Clipboard, Windows, Files, Bookmarks, Emoji,
  Snippets), `f downloads` → Downloads folder first, bookmarks from Brave.
- The footer shows the selected result's Enter action (Open, Copy, Paste, Run, Start, Go,
  Switch) and the open time: 3 to 15 ms.

What the macOS run showed (macOS 27.2, Apple Silicon, December 2026; all 43 automatic checks
passed, 63 cases):

- Apps: 111 found (`/Applications`, `~/Applications`, `/System/Applications`), icons in
  about 50 ms. Empty query lists apps alphabetically until some have been used. `vsc` →
  Visual Studio Code after Recent Projects; `إعدادات` → System Settings.
- Maths, units, currency, tools, prayer (Jerusalem guessed from the time zone), timers,
  emoji, snippets, scripts, quicklinks, the extension (`hi Sam` → Hello, Sam!) and the
  text tools: same results as Windows.
- `w ` (Windows mode) shows "No results": not built for macOS yet, as expected.
- `kill lamhix` is empty when no other Lamhix runs: the test copy hides its own process.
- `port 1` lists node and Docker listeners through `lsof`.
- Bookmarks: 0. Only Chromium browsers are read (Chrome, Brave, Edge, Vivaldi, Chromium);
  Arc and Safari are not, and a Chrome that was never opened has no Bookmarks file.
- Files: the index stops at its 250,000 limit in about 0.7 s (a home folder full of
  repositories).
- Open time: 2 to 30 ms; 90 ms for `kill` and `port`, which run `ps` and `lsof`.
- Window: 720 × 468 points at 396, 446 on the built-in 1512 × 982 screen (scale 2): its top
  edge near the middle, its bottom just above the dock. With the pointer on a 1920 × 1080 screen to the
  right (global 1512, -98): 2112, 442, scale 1, centred on that screen. The test runs open
  it wherever the pointer is; the log line is in global points either way.

## 4. Key-press run

Windows does it all by itself:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test\windows\run-interactive.ps1
```

It opens its own small "Lamhix Test Window" and refuses to press anything unless that window
is in front, so keys never land in your other apps. Reference output:

```
OK   snippet paste          Best regards, Sam
OK   left half              rect -7,0,974,1039 work area 1920x1032
OK   center third           rect 633,0,654,1039
OK   close from panel       Ctrl+K, Close window
OK   timer                  a notification should have appeared
OK   pin, unpin             interactive-pinned.png shows Calculator first with a star
OK   settings screen        a snippet added there is in settings.toml; interactive-settings.png shows it
OK   script command         output: Hello, Sam!; interactive-script.png shows it and مرحبا
```

The 7 px around the rectangles are Windows' invisible resize borders: the visible frame is
exactly 0 to 960 and 640 to 1280.

macOS and Linux:

```sh
bash scripts/test/unix/run-interactive.sh
```

It opens a text file in your editor; click into it when the script asks. macOS needs
**Accessibility** for the app that runs the script, Linux `xdotool` (X11) or `wtype`
(Wayland). It checks the snippet paste, the action panel (`interactive-panel.png`),
pin/unpin (`PIN_APP=…` to choose the app; Calculator on macOS, the first one it finds on
Linux), adding a snippet in the settings screen, a script command, installing, using and
removing an extension of the store, a link of its website and, last, a 3-second timer.
Window layouts and the window switcher are not in this run: try them by hand (34 and 44 in
`testing.md`).

On macOS every key waits for Lamhix to be the front app (up to 3 s) and the run stops
instead of pressing keys anywhere else; it also stops at once if Accessibility is missing.
When the script runs inside another app through a helper process, the permission belongs
to that helper, not to the app: add the helper in Accessibility (again after an update
moves it).

Reference output on macOS 27.2 (December 2026), with TextEdit reading "Best regards, / Sam"
afterwards:

```
OK    snippet paste      Lamhix pasted (log)
LOOK  action panel       interactive-panel.png: Open, Show in folder, Copy path, Pin to top
OK    pin, unpin         interactive-pinned.png shows Calculator first with a star
OK    settings screen    a snippet added there is in settings.toml
OK    script command     interactive-script.png shows Hello, Sam! and مرحبا
OK    timer              a notification should have appeared
```

## 5. The log

`target/test-shots/lamhix.log` should have, with the Windows numbers to compare:

| Line | Windows 11 |
|---|---|
| `N apps from cache` / `scanned N apps in …` | 205 apps, 360 to 580 ms |
| `loaded N icons in …` | 42 to 75 ms from cache |
| `exchange rates updated (N currencies)` | 166 |
| `N bookmarks` | 190 (Brave) |
| `indexed N files and folders in …` | about 42,500 in 0.3 to 0.6 s |
| `request -> first frame: …` | 3 to 15 ms |
| `window at x y w h scale s` | one per show |

Memory after a few minutes: about 100 MB.

## 6. By hand (no script can judge these)

1. The hotkey (Alt+Space; Option+Space on macOS) opens and closes it, ten times quickly.
   On macOS it has no Dock icon and is not in Cmd+Tab, and the menu bar stays the app
   you were in.
2. Its top edge sits on the middle line of the screen, so the results open
   downwards (pulled up only to stay clear of the dock or taskbar); it rises a little into
   place. With two screens it opens on the one under the pointer: move the
   pointer to the other screen and press the hotkey.
3. You can type at once; clicking elsewhere hides it; focus goes back to your app.
4. The icon: in the tray / menu bar, on `lamhix.exe` in Explorer, and in the notification
   (on macOS the notification shows Script Editor's icon for now, see section 8).
5. A timer's notification looks right and makes the usual sound.
6. Ctrl+K (Cmd+K) panel: ↑ ↓ Enter work, Esc closes the panel first, then the window.
7. `restart`: one Enter shows "Press Enter again" in orange; Esc cancels.
8. Starting Lamhix twice shows the running one; Ctrl+Q (Cmd+Q) quits.
9. `lamhix autostart on`, log out and in: it is running.
10. Settings screen (the gear at the right of the search field, or Ctrl+, / Cmd+,):
    - ← → or Tab change section, ↑ ↓ move, Enter changes, Esc goes back.
    - Each switch flips and stays flipped after closing and opening Lamhix.
    - Web search opens a list; the choice shows in the last row of a search.
    - Hotkey: Enter, then press a new combination (e.g. Ctrl+Shift+L); it works at once
      from another app, and the old one no longer does. Set it back afterwards.
    - Clipboard history off: copies are no longer recorded, with no restart.
    - Extensions: Prayer Times off, then `salah` offers "Turn on Prayer Times"; on, it
      shows the times. City "Amman" changes the subtitle to Amman.
    - Snippets and Aliases: add, change (Enter on one), remove (Delete twice, or Remove).
    - `settings.toml` keeps its comments after all that.
11. The tray menu's **Settings…** opens the launcher on the settings screen.
12. Right-click a result: its actions open next to the pointer and the row is selected;
    a click outside closes them without opening anything.
13. **Open Script Commands Folder**: the folder opens with two examples. `hello Sam`
    shows "Hello, Sam!" as a row; **Copy My IP Address** copies it with a notification.
    Add your own script; it appears the next time Lamhix opens.
14. `volume up` / `volume down` / `mute`: the system's volume changes (Windows shows its
    own overlay). `dark mode` twice: the system goes dark, then back.
15. `kill notepad` with Notepad open: Enter once arms the row, a second Enter ends it and
    the row leaves the list. `port 3000` with `python -m http.server 3000` running shows
    python; ending it stops the server.
16. `p ` lists folders you opened in VS Code or Zed; Enter opens the folder in that editor.
17. `json` alone after copying `{"a":1}`: the formatted text, "of the copied text".
18. A release build (Actions > Release > Run workflow): the Windows setup installs without
    asking for administrator rights, starts Lamhix, and the uninstaller removes it; the
    macOS disk image opens with right-click > Open; `./install.sh` on Linux adds a menu entry.
19. With a snippet `sig`, type `;sig` in Notepad, a browser field and a chat app: it turns
    into the snippet, and a new line in it doesn't send the chat message. In Lamhix's own
    search box `;sig` only lists it. Off in Settings > Snippets: `;sig` stays as typed.
    On macOS it needs Accessibility for Lamhix; without it a notification says so, and
    allowing it takes effect within a few seconds.
20. Settings > General > Theme: Light and Dark change the launcher and the settings screen
    at once; with System, switching the system between light and dark (or typing `dark
    mode` in Lamhix) changes them too, while the launcher is open. Every accent colour
    tints the selected row, the cursor, matched letters and the logo.
21. `extensions folder` and Enter opens the extensions folder with `hello` in it; `hi Sam`
    lists "Hello, Sam!", "Say it louder" changes it to capitals, and the second `lamhix`
    process that runs it is gone from the task manager once Lamhix closes. Change its
    keyword in `extension.toml`: the new one works on the next open.

    `store ` lists what there is to add: Enter on Weather installs it, `weather amman`
    shows the weather, Ctrl+K on its row in the store removes it. `weather amman` without
    it offers **Get Weather**, and Enter there shows the weather at once.
    All of them show the drawing in their `icon.svg`, sharp at any scale of the screen.

    With Lamhix running and then without it, `start lamhix://store/weather` (Windows),
    `open …` (macOS) and `xdg-open …` (Linux) show Weather in the store, in front of the
    other windows, and install nothing.

22. Updates, with a published release newer than the installed one (bump `version` in
    `Cargo.toml`, tag, publish the draft):
    - **Check for Updates** on a copy installed from the previous release: "Updating
      Lamhix to …", then it closes and comes back hidden with "Lamhix is up to date /
      Updated to …". The hotkey still works; on macOS, check paste still does (see the
      platform notes in docs/development.md).
    - Windows: the installer runs silently and starts Lamhix again by itself.
    - Linux: `~/.local/bin/lamhix` is the new one; start at login is as it was.
    - A copy from `cargo run` says the new version is out and opens the release page.
    - With the launcher open or a timer running, the update waits until both are done.

    The macOS path was tried end to end against a stand-in server (`LAMHIX_UPDATE_API`
    pointing at a local server that serves `releases/latest`, the disk image and
    `SHA256SUMS`): the app in a test folder was swapped for the new one, the disk image
    was detached, and the new copy started with `--hidden --updated` and the test
    copy's variables. A wrong checksum left the app as it was, and the next automatic
    check did not install the same version again.

    The signature was tried the same way on Windows, with a key made for the test and a
    small program in place of the installer. `lamhix update` ran it only from the signed
    release: not without `SHA256SUMS.minisig`, not with other checksums beside the old
    signature, and not with another file beside the signed checksums.

23. Welcome tour and "What's new". Test copies skip both unless `LAMHIX_WELCOME=1`; give
    the copy a new `LAMHIX_INSTANCE` so its data folder doesn't exist yet:
    - A new install opens on the tour even when started with `--hidden`. Enter and the
      arrow keys move through it, Esc skips it; a click on an example types it into the
      search and the footer offers "Back to the tour · n of m" (× ends it). Hiding the
      launcher half way brings the tour back at the same step on the next open.
    - The first page changes the hotkey that opens Lamhix, and the next one (after the
      permission on macOS; not on Wayland) sets those of the clipboard history, text from
      the screen and the wrong keyboard. A combination is saved as soon as it is pressed,
      and holding it down doesn't set it off. One already used says by what. Esc, Next and
      hiding the launcher stop listening, and the hotkeys work again.
    - Started again after it: no tour. A data folder without `welcome.json` (someone who
      used Lamhix before): no tour either.
    - With `welcome.json` saying an older version, start with `--hidden --updated` and
      `LAMHIX_UPDATE_API` at a server serving `repos/lamhix/lamhix/releases/tags/v<this
      version>`: the next open shows its "What's new" lines; Got it, and it doesn't come
      back. A release without a `## What's new` heading shows nothing.
    - **Welcome Tour** in the search opens it again. On macOS, the Accessibility step
      turns to "Allowed" within a second of switching Lamhix on in System Settings.

## 7. Lessons from the Windows run

- Never send keys to "whatever is in front" without checking what that is. A first try
  pasted and moved windows in the browser that happened to be in front; the Windows script
  now uses its own window and checks it is in front first.
- After stopping Lamhix, wait a second before starting it again; otherwise the new one finds
  the old one's single-instance pipe, hands over and exits (the runners do this).
- Rebuild the release binary after every change: a stale build made the snippet cases fail
  once.
- Windows only lets an app come to the front when it gets a real hotkey or click; a copy
  started by a script and shown with `lamhix search` may stay behind the terminal. The
  test settings give the copy its own hotkey (Ctrl+Alt+Shift+F11), which the Windows
  runner presses before each check. While you are using the computer Windows may also
  refuse to put the runner's test window in front; the runner then stops before pressing
  anything. Run the key presses with hands off the computer.
- .NET's SendKeys types letters as Unicode packets, which carry no key code. GPUI ignores
  those as key presses (they still type text), so a shortcut with a letter, such as recording
  Ctrl+Shift+L as the hotkey, must be sent with real key codes (`keybd_event`). A real
  keyboard is fine.

## 8. Lessons from the macOS run

- A Unix socket file stays behind when Lamhix is killed (the runners stop it with `pkill`),
  and the next start could not listen on it: `lamhix search`, `lamhix toggle` and a second
  start all said "not running". Lamhix now takes over a socket nobody answers on.
- `read` with `IFS=$'\t'` merges two tabs in a row, so a case with an empty query (`empty`)
  shifted every field. The Unix runner splits the tabs by hand.
- The Unix runner did not copy the example extension, so `hi Sam` failed; it does now, like
  the Windows one.
- macOS lists apps whose names start with a dot (Karabiner's hidden helper) unless skipped;
  Lamhix skips them, as Finder does.
- Screen Recording is asked for by the app that runs the script (Terminal, Ghostty…),
  not by Lamhix. Contact sheets need ffmpeg; without it,
  `uv run --with pillow` and a few lines of Python do the same.
- Key presses sent with one `osascript` each arrived late, out of step with the script:
  the settings check ended in the wrong section and the pin check pinned on its second try.
  `press` now sends all its keys in one `osascript`, with a short delay between them.
- A guard that sends an empty keystroke passes even without Accessibility; a lone Shift
  (key code 56) does not, and changes nothing in the front app.
- The test copy used to share `frecency.json` (pins, usage) and `clipboard.json` with the
  Lamhix you use, on Windows too: a run pinned Calculator for real and filled the clipboard
  history. With `LAMHIX_INSTANCE` set they now live in `lamhix-<instance>`.
- The Snippets section starts with "Expand in any app" now; the Windows runner already
  pressed Down to reach "Add a snippet", the Unix one now does too.
- **Fixed (macOS):** the first time Lamhix was shown after it had posted a notification (a
  timer, a script command) it did not come to the front: the window appeared but keys still
  went to the app you were in (3 times out of 3). `notify-rust`'s `mac-notification-sys`
  passes the process off as Finder, since a bare binary has no bundle identifier. macOS now
  posts notifications with `osascript -e 'display notification …'` from its own process
  (`native::notify`): 9 shows out of 9 came to the front afterwards. The notification shows
  Script Editor's icon (it showed Finder's before); a Lamhix icon needs the `.app` bundle
  and the UserNotifications framework.
- Installed as Lamhix.app it showed in Cmd+Tab and the Dock, though Info.plist sets
  `LSUIElement`: GPUI makes every windowed app a regular one. Lamhix now sets the
  accessory policy itself (`main.rs`). Bringing the app forward on show then lost a key
  press now and then and sent a pasted snippet to the wrong app, since macOS did not
  always hand focus back on hide. So the launcher window, already a non-activating panel,
  now takes the keyboard without activating the app, as Spotlight does: the app you were
  in stays active and a paste lands there. Checked: typing reached the panel 6 of 6
  times, Enter right after a fresh start 3 of 3, a click on another window hid it 3 of 3,
  and two full key-press runs pasted into TextEdit. The first run after a rebuild lost
  its first Enter once (the new binary's first launch is slow).
- System Events never names an accessory app the frontmost process, so the runners'
  safety check now asks Core Graphics whether the test copy's window ("lamhix"; the
  installed app is "Lamhix") is on screen before pressing keys.
- ChatGPT's desktop app holds Option+Space. A combination another app holds never
  reaches Lamhix, not even while recording a hotkey in Settings, which says so now.
- Snippet keywords now work on macOS too, through a Core Graphics event tap (needs
  Accessibility). Typing `hi ;sig ok` into TextEdit with real key events gave
  "Hi Best regards," / "Sam ok". Pasting now posts Cmd+V the same way instead of asking
  System Events through osascript, which also needed Automation permission: with
  Accessibility allowed, pasting from the installed app still did nothing.
