# Testing a build by hand

For the full scripted run (screenshots of every case, key-press checks and the numbers to
compare with), see [test-runbook.md](test-runbook.md).

A checklist for macOS and Linux. Run all of it in one go and write down what you see in the
report at the end: what worked, what didn't, the log, and a screenshot of the window.

## 1. Build

```sh
git clone https://github.com/lamhix/lamhix.git && cd lamhix
cargo test --workspace                   # all should pass
cargo build --release -p lamhix
```

Linux (Debian/Ubuntu) needs these first:

```sh
sudo apt-get install -y libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev \
  libxcb1-dev libfontconfig-dev libvulkan-dev libgtk-3-dev libxdo-dev
```

Fedora: `sudo dnf install libxkbcommon-x11-devel wayland-devel libxcb-devel fontconfig-devel vulkan-loader-devel gtk3-devel libxdo-devel`.
Arch: `sudo pacman -S libxkbcommon-x11 wayland libxcb fontconfig vulkan-icd-loader gtk3 xdotool`.

## 2. Run with logs

```sh
RUST_LOG=lamhix=info,lamhix_core=info ./target/release/lamhix --hidden 2> lamhix.log &
sleep 3
./target/release/lamhix show
```

Keep `lamhix.log`: it has the app count, timings, and every error.

## 3. What to try

Mark each one ✅ or ❌, with a note if ❌.

**Start and show**

1. `lamhix.log` says `N apps from cache` or `scanned N apps`. Write down N and the times.
2. The window appears centred, with rounded corners and a blurred or dark background.
3. Hotkey: Option+Space (macOS) or Alt+Space (Linux X11). On Wayland the hotkey can't work;
   instead bind `lamhix toggle` in your compositor (sway: `bindsym Mod4+space exec /path/to/lamhix toggle`;
   GNOME: Settings → Keyboard → Custom Shortcuts; Hyprland: `bind = SUPER, SPACE, exec, /path/to/lamhix toggle`).
4. Press the hotkey (or run `lamhix toggle`) ten times quickly. Does it open and close every
   time? Write down the `request -> first frame` lines from the log (fastest and slowest).
5. When it opens, can you type right away, without clicking?
6. Click another window: does Lamhix hide?
7. After hiding, does focus go back to the app you were in?

**Apps**

8. Are the apps you have installed there? Name any that are missing.
   `cargo run -p lamhix-core --example list_apps -- --all` lists everything it found.
9. Do the apps show real icons? How many show only a letter?
10. Enter opens the selected app. Alt+1 … Alt+9 open the first nine.
11. Open the same app three times, then open Lamhix with nothing typed: is that app on top?
12. Cmd+R / Ctrl+R rescans. Install or remove an app and check it appears/disappears.

**Search**

13. Type part of a name with letters missing (`vsc`, `frfx`): the right app is first and the
    matched letters are highlighted.
14. Wrong keyboard layout: switch to the Arabic layout and type `chrome` (or `firefox`, `brave`,
    any installed app) as if on English keys. It should still find it. Try Russian too if you have it.
15. Arabic words: `إعدادات`, `حاسبة`, `طرفية` (with the Arabic layout).

**Calculator**

16. `(2^10 + 24) * 3` shows `3,144` on top; Enter copies it. Paste somewhere to check.
17. `5 km to mi`, `100 c to f`, `1.5 gb to mb`, `90 min to h`.
18. `٣ × ٤` (Arabic digits) gives 12.
19. Typing an app name never shows a calculator row.

**Commands**

20. `./target/release/lamhix search "2+2"` opens with `2+2` typed.
21. `./target/release/lamhix autostart on`, log out and back in: is Lamhix running
    (`pgrep lamhix`)? Then `autostart off`. The file is
    `~/Library/LaunchAgents/com.lamhix.launcher.plist` on macOS, `~/.config/autostart/lamhix.desktop` on Linux.
22. Starting `./target/release/lamhix` a second time shows the running one instead of a second copy.
23. Cmd+Q / Ctrl+Q quits. `pgrep lamhix` shows nothing after.

**Commands, web and tools**

25. `lock` → Lock Screen first. Enter locks the screen. (macOS: turns the display off, which locks
    when a password is required after sleep.)
26. `restart` → Enter once shows "press enter again" in orange; Esc cancels. Don't press twice
    unless you want to restart.
27. `قفل` and `إطفاء` find Lock Screen and Shut Down.
28. Copy a few lines, type `tr ` and paste: Lamhix shows them as one line, and Google
    Translate gets them as they were, also a whole page. `yt lofi` opens YouTube search. `github.com` opens the site. `rust gpui` ends with
    "Search Google for …".
29. `#ff8800` shows three colour rows with an orange swatch. `uuid`, `password 24`, `ip` copy.
30. `b64 hello` → `aGVsbG8=`; `time in tokyo`; `1700000000` shows a date.
31. `:fire` shows 🔥 first; Enter copies it. Do emoji render in colour?
32. **Lamhix Settings** opens `settings.toml` in an editor. Change `hotkey` to `"Ctrl+Shift+Space"`,
    save, open Lamhix once with the old key: the new key works from then on. Put
    `[aliases]` `gh = "https://github.com"`, then type `gh`.
33. Clipboard history (off by default on macOS and Linux): add `clipboard_history = true` to
    settings and restart Lamhix, copy three texts, type `clip `. Enter copies the old one back.
34. `w ` (window switcher) lists the open windows, the front one first (empty on Linux for
    now). Enter goes to one, also a minimised one; Ctrl+K / Cmd+K, **Close window** closes
    it. macOS: only windows of the current Space, and without Accessibility there is one row
    that opens that setting.

**Batch 3**

35. `bluetooth`, `display`, `wifi`, `sound`: the Settings rows open the right page (System
    Settings on macOS; GNOME or KDE settings on Linux).
36. `prayer` shows six times for your city (guessed from the time zone; set `[prayer]` in settings
    otherwise) with the next one marked. `qibla` and `hijri` answer too.
37. `100 usd to jod` and `50 eur in try` convert (the first run needs the network). The log says
    `exchange rates updated`.
38. Add `[snippets]` with `sig = "Best,\nName"` and `stamp = "{datetime}"` to settings. In a text
    editor, open Lamhix, type `sig`, Enter: the text is pasted there. macOS asks once for
    Accessibility permission; Linux needs `xdotool` (X11) or `wtype` (Wayland). `;` lists all.
39. `:fire` and `clip ` now paste too. Without the permission or tools the text is still copied.
40. `timer 10s`, Enter: a notification about ten seconds later. `timer` lists running timers;
    Enter on one cancels it.
41. `f ` and part of a file name in your home folder (the log says `indexed N files … in …`).
    `fo ` and part of a folder name outside it, such as one on a second disk: only folders
    are listed, and Enter opens one.
    Write down N and the time.
42. `github` (or a site you bookmarked in Chrome, Brave or Edge) shows bookmarks; `b ` lists
    only bookmarks. The log says `N bookmarks`.
43. Ctrl+K / Cmd+K on a result opens the action panel; ↑ ↓ and Enter pick, Esc closes it.
    On an app: **Show in folder**, **Pin to top**. Pin one, open Lamhix with nothing typed:
    it is first with a ★. Unpin it again.
44. `left half`, `right two thirds`, `maximize`, `center`: the window you were in moves, clear
    of the menu bar, dock and taskbar. `next display` with two displays. On macOS the log says
    `window moved: true`, with where it should be and where it is; try Finder, a browser and
    a window in full screen (a notification says to leave it first). On Linux the log says
    it is not available yet.

44a. `export settings`, save the file, take it to another computer (a Mac's file to Windows
    and back too) and `import settings` there: it lists what is in the file, Enter brings
    it in. Snippets, colours, scripts and the hotkeys of apps both computers have work at
    once; the last row says where what was replaced is kept.
43b. Ctrl+K / Cmd+K on an app that runs: **Quit completely** also ends one that hides beside
    the clock; with unsaved work it asks, and stays open if you cancel. **Restart** opens it
    again. **Force quit** and **Uninstall…** (**Move to Trash** on a Mac) ask for a second
    Enter; ↓ or Esc takes it back. Windows: **Run as administrator** brings up Windows'
    question, and No does nothing. Neither quitting nor uninstalling shows for File Explorer,
    the Finder and other parts of the system.
44b. Windows and macOS: put a browser, an editor with a project and a folder side by side,
    type `ws work`, Enter. Close one, move another, minimise the third, then type `work`,
    Enter: all three come back in their places, and windows that aren't in it stay as they
    were. Open Lamhix right after: it stays in front. With two displays, each window returns
    to its own. Ctrl+K / Cmd+K on it: rename it, give it a hotkey, delete it. On a Mac
    without the Accessibility permission, `ws ` offers to open that page of the settings.

**Batch 4**

45. Find an app, Ctrl+K / Cmd+K, **Set hotkey…**, press Ctrl+Alt+Y (Control+Option+Y). Close
    Lamhix and press it: the app opens. Settings > Hotkeys lists it; remove it there.
    Set Ctrl+Alt+O on another one: it is saved at once. Ctrl+K / Cmd+K, **Add a second
    key…**, press W. Setting Ctrl+Alt+O on a third app now asks for its second key at once. In another app
    Ctrl+Alt+O then W opens it, and W alone still types w, also two seconds after
    Ctrl+Alt+O.
46. **Set short name…** on another app: type `zz`, Enter. Typing `zz` puts it first.
47. Give **Fix Wrong Keyboard Layout** a hotkey. In a text editor type `hgsghl` with the
    English keyboard on, select it, press the hotkey: it turns into السلام. Select that and
    press again: `hgsbl` (G then H types the same as B). Then paste somewhere: what you had
    copied before is still there. macOS needs Accessibility, X11 `xclip` or `xsel`, Wayland
    `wl-paste`. The Arabic keyboard meant is Windows' (on macOS, "Arabic – PC").
48. Clipboard history on: copy some text, a picture from a web page (not on Linux) and a file.
    `clip ` lists all three with a preview beside the list. Enter pastes the picture into a
    chat or document, and the file into a folder. Ctrl+K / Cmd+K: **Pin to top** keeps one
    first, even after **Clear Clipboard History**; **Delete from history** removes it.
    `clip image` lists only pictures.
49. Two computers on one network, best a Windows PC and a Mac. On one, **Connect Another
    Computer** and Enter shows a code; type it on the other (**Type a code**). Allow what
    Windows and macOS ask about the network. Both show the other with a green dot.
    - Copy text on each: `clip ` and Tab shows it on the other within a second or two, and
      Ctrl+V there still pastes that computer's own last copy.
    - **Paste from Other Computer** with a hotkey pastes in an editor; the clipboard is as
      before.
    - Copy a screenshot: it arrives by itself, and Enter pastes it in a chat or document.
    - Copy a file and a folder: their names arrive, and Enter pastes them into a folder. Do
      it with one of a few GB too: the row says how far it is, Enter there stops it, and
      once it is there a notification says so and Ctrl+V / Cmd+V pastes it. Turn the Wi-Fi
      off for a few seconds in the middle: it goes on. A program copied from a Mac to a Mac
      still runs, and names in Arabic stay as they are.
    - Copy a password from a password manager: it does not arrive. Nor does anything from an
      app named in **Never from these apps**, or while sharing is paused.
    - Put one to sleep, copy on the other, wake it: the text arrives. Move both to another
      network: they find each other again.
    - **Remove** on one: it is gone on both, with its copies.

**Resources**

24. Memory after a few minutes: `ps -o rss= -p $(pgrep lamhix)` (in KB).

## 4. Report

```
OS and version:            (e.g. macOS 15.2 M2 / Ubuntu 24.04 GNOME Wayland / Arch sway)
Display server (Linux):    X11 or Wayland, which compositor
cargo test:                pass / fail (paste failures)
Checklist:                 1 ✅  2 ✅  3 ❌ (note) ...
Apps found / time:
Open time (fastest/slowest):
Memory:
Missing apps or icons:
```

Attach `lamhix.log` and one screenshot of the open window with a search typed.
