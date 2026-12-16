# Test runbook

Every check Lamhix has been through, in the order to run them, with what passed on
Windows 11 as the reference. On a new machine (macOS, Linux) run the same steps and compare;
nothing here needs to be worked out again. `docs/testing.md` is the shorter checklist for
someone trying a build by hand.

Scripts live in `scripts/test/`:

| File | What it is |
|---|---|
| `cases.tsv` | Every visual case: id, what to type, what the window should show |
| `settings.toml` | Settings for test runs (two snippets, clipboard history on); `LAMHIX_SETTINGS` points Lamhix at it so your own settings stay untouched |
| `windows/run-visual.ps1` | Types each case into Lamhix and saves a screenshot of the window |
| `windows/run-interactive.ps1` | Paste, window layouts, close from the action panel, timer, pin and unpin, checked automatically |
| `unix/run-visual.sh` | The visual run on macOS and Linux |
| `unix/run-interactive.sh` | The key-press checks on macOS and Linux |

Both runners stop a running Lamhix and start the release build with the test settings.

## 1. Static checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p lamhix-core        # 77 tests
cargo test -p lamhix             # 3 tests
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
```

The 7 px around the rectangles are Windows' invisible resize borders: the visible frame is
exactly 0 to 960 and 640 to 1280.

macOS and Linux:

```sh
bash scripts/test/unix/run-interactive.sh
```

Open an empty text editor first (TextEdit, gedit, kate…) and click into it when the script
asks; keys go to whatever is in front. macOS needs **Accessibility** for the terminal, Linux
`xdotool` (X11) or `wtype` (Wayland). It checks the snippet paste, the action panel
(`interactive-panel.png`), a 3-second timer and pin/unpin (`PIN_APP=…` to choose the app;
Calculator on macOS, Files on Linux). Window layouts and the window switcher are Windows
only for now, so they are not in this run.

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
2. It opens just above the middle of the screen and rises a little into place.
3. You can type at once; clicking elsewhere hides it; focus goes back to your app.
4. The icon: in the tray / menu bar, on `lamhix.exe` in Explorer, and in the notification.
5. A timer's notification looks right and makes the usual sound.
6. Ctrl+K (Cmd+K) panel: ↑ ↓ Enter work, Esc closes the panel first, then the window.
7. `restart`: one Enter shows "Press Enter again" in orange; Esc cancels.
8. Starting Lamhix twice shows the running one; Ctrl+Q (Cmd+Q) quits.
9. `lamhix autostart on`, log out and in: it is running.

## 7. Lessons from the Windows run

- Never send keys to "whatever is in front" without checking what that is. A first try
  pasted and moved windows in the browser that happened to be in front; the Windows script
  now uses its own window and checks it is in front first.
- After stopping Lamhix, wait a second before starting it again; otherwise the new one finds
  the old one's single-instance pipe, hands over and exits (the runners do this).
- Rebuild the release binary after every change: a stale build made the snippet cases fail
  once.
