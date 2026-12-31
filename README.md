<div align="center">

<img src="assets/lamhix-256.png" width="112" alt="Lamhix">

# Lamhix

**A launcher that opens before you finish pressing the key.**

Apps, files, maths, currencies, emoji, clipboard history, snippets, window layouts,
workspaces and your own commands, in one box. Native on Linux, macOS and Windows, written in Rust.

[![Latest release](https://img.shields.io/badge/download-latest%20release-6b7a3a)](https://github.com/lamhix/lamhix/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-6b7a3a)](LICENSE)
![Linux, macOS, Windows](https://img.shields.io/badge/Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-native-444)

[Install](#install) · [What you can type](#what-you-can-type) · [Extensions](https://github.com/lamhix/extensions) · [Languages](docs/languages.md) · [Linux](docs/linux.md) · [Building from source](#building-from-source)

<a href="https://youtu.be/_pRmqv6nKw4"><img src="docs/screenshots/demo.jpg" width="640" alt="Play the demo: the weather in Lisbon in Lamhix, beside the icons of nine extensions"></a>

[Watch the demo](https://youtu.be/_pRmqv6nKw4), two minutes, or [the short film](https://youtu.be/I8GIyTdjPMQ), 38 seconds

</div>

## Why Lamhix

- **Fast.** 10-20 ms from the hotkey to the window on screen, less than the key takes to come
  back up. A search takes a fifth of a millisecond. No web view, no Electron: it is drawn on
  the GPU with
  [GPUI](https://github.com/zed-industries/gpui), the framework behind the Zed editor.
- **Light.** Under 2 MB of memory while it waits in the background on Windows.
- **Everything built in.** Calculator, units, currencies, emoji, clipboard history,
  snippets that expand in any app, text copied straight off the screen, window layouts,
  timers, colour and text tools, with nothing to add first.
- **Your whole desk in a word.** Save the windows you work with as a workspace, and one
  word or hotkey opens them all again, each in its place.
- **Copy here, paste there.** Text, images, files and whole folders you copy on one computer
  can be pasted on the other, straight over your own network and encrypted.
- **Goes where you go.** One file takes your settings, snippets, hotkeys, workspaces and
  scripts to another computer, also from Windows to a Mac.
- **Yours to extend.** A few lines of JavaScript make an extension, the same on every system
  and kept away from your files, that others can add with one Enter. And any script on your
  computer, in any language, becomes a command.
- **Speaks your language.** Commands, settings, timers and cities have their names in 18
  languages beside English, all on at once: `bloquear`, `锁屏` and `قفل` lock the screen. And
  search typed with the wrong keyboard layout still on is understood, for 37 keyboards:
  `срщьу` and `ؤاقخةث` both find Chrome. Each is a plain list of words or keys;
  [add yours](docs/languages.md).
- **Open source.** GPL-3.0, no account, no telemetry.

<table>
<tr>
<td><img src="docs/screenshots/maths.png" alt="Maths"></td>
<td><img src="docs/screenshots/currency.png" alt="Currency conversion"></td>
</tr>
<tr>
<td><img src="docs/screenshots/colour.png" alt="Colours in every format"></td>
<td><img src="docs/screenshots/window-layouts.png" alt="Window layouts"></td>
</tr>
</table>

## Install

Download the file for your system from the
[latest release](https://github.com/lamhix/lamhix/releases/latest), then press
**Alt+Space** (**Cmd+Space** on macOS) anywhere. The first open walks you through the
rest in a short tour, and shows the hotkeys that are ready for the clipboard history, text
from the screen, asking the AI about the screen, the wrong keyboard and moving windows with the
mouse, to keep or to change; **Welcome Tour** in Lamhix shows it again.

- **Linux:** run this line. It downloads the latest release, checks its signature and
  installs it to `~/.local/bin` with a menu entry, then says what is left to do on your
  distribution and desktop:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/lamhix/lamhix/main/packaging/linux/get.sh | sh
  ```

  Or unpack the `.tar.gz` and run `./install.sh`; with `--uninstall` it removes Lamhix.
  On Arch it is also in the AUR, as [`lamhix-bin`](https://aur.archlinux.org/packages/lamhix-bin).
  Tested on Ubuntu, Debian, Fedora, Arch, Manjaro, openSUSE and Omarchy, with GNOME, KDE,
  Xfce, i3, sway, Hyprland and dwm.
  [More about Linux](docs/linux.md).
- **macOS:** open the `.dmg` and drag Lamhix to Applications, or use Homebrew:

  ```sh
  brew install lamhix/tap/lamhix
  ```

  It isn't notarized yet, so the first time macOS refuses to open it: go to System Settings > Privacy & Security and
  choose **Open Anyway** next to Lamhix. Cmd+Space opens Spotlight until you turn
  that off in System Settings > Keyboard > Keyboard Shortcuts > Spotlight, or you pick other
  keys in Lamhix. The tour starts with all that macOS asks you to allow: Accessibility
  (which macOS 27 calls Device Control and Data Access and 27.3 System & App Protection
  Override) to paste, expand snippets and move windows, Screen Recording to read text on the
  screen, Full Disk Access to find files, and Automation for sleep, restart and dark mode.
  Each is up to you, and the rest works without it. The next page has a switch that starts
  Lamhix when you log in.
- **Windows:** run `lamhix-…-windows-x64-setup.exe`. It installs for you only (no
  administrator rights) and starts Lamhix when you sign in, unless you untick that.
  Windows may say it "protected your PC", because the installer isn't signed yet: choose
  **More info**, then **Run anyway**.

Lamhix keeps itself up to date: it checks for a new release every few hours and installs
it while you aren't using it. **Check for Updates** in Lamhix does it now, and after an
update it shows what is new. Every feature, with a short film of it, is in the
[docs](https://lamhix.com/docs/).

## What you can type

### Find and open

| Type | Get |
|---|---|
| An app's name, or a few letters of it | The app; the ones you open often rise to the top |
| `f invoice` | Files and folders by name: your home folder, other disks (Windows), and folders anywhere else |
| `fo photos` (or `مجلد صور`) | Folders only, on the whole computer |
| `github`, `b rust` | Browser bookmarks (Chrome, Brave, Edge, Vivaldi, Chromium) |
| `p lamhix` | Folders recently opened in VS Code, Cursor, VSCodium, Windsurf or Zed |
| `bluetooth`, `display`, `wifi` | That page of the system settings |
| `yt rust`, `gh gpui`, `wiki rust`, `maps cafe` | Search that site; anything ends with a web search row |
| `jira 123` | Your own quicklinks: an address with what you typed in place of `{query}` |

### Answers

| Type | Get |
|---|---|
| `(2^10 + 24) * 3`, `sqrt(2)`, `2*pi` | The answer on top; Enter copies it |
| `5 km to mi`, `72 f in c`, `1.5 gb to mb`, `90 min to h` | Unit conversion |
| `100 usd to eur`, `50 دينار بالدولار` | Currency conversion with daily rates |
| `now`, `1700000000`, `time in tokyo`, `الوقت في دبي`, `days until 2027-01-01` | Time answers |
| `:fire`, `:thumbsup`, `:قلب` | Emoji, Enter pastes it where you were typing |
| `#ff8800`, `rgb(…)`, `hsl(…)` | The colour in every format, with a swatch |
| `tr hello`, `tr hello to spanish`, `ترجم مرحبا` | Google Translate, into the language of your system or keyboard, the one you choose in the settings, or the one you name; pasted text keeps its lines |
| `uuid`, `password 24`, `ip` | Generate or look up; Enter copies |
| `b64 …`, `urlencode …`, `json {…}`, `sha256 …`, `case my text`, `count …` | Encode, format, hash, change case, count. Typed alone they use the last copied text |

### Convert files

Select files in your file manager, or copy them. The copy is beside the original, with how much
smaller it is, and nothing leaves your computer. [More](docs/converting.md).

| Type | Get |
|---|---|
| `to jpg`, `to mp4`, `to csv` | Photos, videos, sound, subtitles, Excel tables, Word and PDF as another kind, several at once |
| `compress`, `under 10 mb`, `to mp4 under 25 mb` | Smaller, or no larger than you say |
| `extract audio`, `to gif`, `images to pdf`, `merge pdf`, `split pdf`, `remove location` | The sound of a video, a GIF of it, one PDF of pictures, PDFs joined or split, photos without where they were taken |

### Ask an AI

Add one or several in Settings › AI: your ChatGPT plan, Claude Code, a key for OpenAI, Claude or
Gemini, or Ollama on your own computer. Until then nothing is sent.
Each model says which of them it is from. [More](docs/ai.md).

| Type | Get |
|---|---|
| `ai` | Your chats with it |
| `ai screen`, or its hotkey | Drag over any part of the screen, and ask about it |
| `why is the sky blue?`, `ai three names for a cat` | The answer in the same box; type on to ask more, Enter copies it |
| `fix spelling`, `make shorter`, `make friendlier`, `translate selected` | The text you selected in any app, rewritten; Enter puts it in the place of the old one |
| `summarize`, `explain this` | What the selected text says, in short or in simple words |

### Copy, paste and type

| Type | Get |
|---|---|
| `clip `, then Tab | The text, images, files and folders you copied on your [other computer](#copying-between-computers) (Linux, macOS, Windows) |
| `clip ` (or `حافظة `) | Clipboard history: the text, images, files and folders you copied, with a preview; Enter pastes, Ctrl+K pins what you want to keep (what a password manager marks as secret is left out, and Settings › Clipboard turns it off) |
| `screen text` (or `نص من صورة`), or its hotkey | Drag over any part of the screen and the text in it is copied: error messages, videos, pictures. Arabic too, and nothing leaves your computer |
| `;` and your snippets | Saved text pasted where you were typing, with `{date}`, `{clipboard}`… |
| `;sig` in any app | Turns into your snippet called sig as you type, no launcher needed (Linux with X11, macOS, Windows) |
| `fix layout` (or `لغة غلط`), or its hotkey | Text you selected in any app, typed with the wrong layout on, turns into what you meant: `hgsghl` becomes السلام, and `ؤاقخةث` becomes chrome |

### Windows

| Type | Get |
|---|---|
| `ws work`, `جلسة شغل` | Save the open windows as “work”, then bring them all back, each in its place |
| `w `, `w report` | Switch to an [open window](#moving-and-switching-windows) |
| `left half`, `center third`, `نص يمين`, `تكبير` | [Move the window](#moving-and-switching-windows) you were in |

### Your computer

| Type | Get |
|---|---|
| `timer 25m tea`, `مؤقت ١٠ دقائق` | A timer with a notification; `timer` lists and cancels them |
| `kill chrome`, `port 3000` | End a program, or whatever listens on a port |
| `lock`, `sleep`, `restart`, `قفل`, `إطفاء` | System commands (the risky ones ask for a second Enter) |
| `volume up`, `mute`, `dark mode`, `الوضع الليلي` | Sound and light / dark appearance |

### Other languages

| Type | Get |
|---|---|
| `ؤاقخةث`, `срщьу` | Chrome: what you typed with the wrong keyboard layout on ([37 languages](docs/languages.md), such as Arabic, Russian, Greek, Ukrainian, Persian, Hindi, Thai and Korean) |
| `bloquear`, `redémarrer`, `锁屏`, `قفل`, `٣ × ٤` | Apps, commands, settings, timers, currencies, cities and emoji in [18 languages](docs/languages.md) beside English, with or without accents, and Arabic digits in maths ([add yours](docs/languages.md)) |

### Keys

| Key | Action |
|---|---|
| Alt+Space (Cmd+Space on macOS) | Show / hide |
| ↑ ↓ | Move the selection |
| Tab, → | Take the rest of the name, shown faintly after what you typed. Where there is none, Tab goes to the next result (in the clipboard history to the other computer's list, with one connected) |
| Enter | Open, copy or run the selected result |
| Alt+1 … Alt+9 | Open one of the first nine results |
| Ctrl+K (Cmd+K), or right-click | More actions: run as administrator, quit, restart, uninstall, show in folder, pin to top, set a hotkey… |
| Your own | Any app, command, folder, snippet or script can have a hotkey that works in every app |
| Ctrl+Z (Cmd+Z) | Undo what you last deleted or changed in Lamhix |
| Ctrl+, (Cmd+,) | Settings |
| Ctrl+F (Cmd+F) in the settings | Find a setting. Typing does it too |
| Esc | Close |
| The arrow at the top left | Back to the search, from the clipboard history, a chat and other pages |

## What you can do with an app

Find it and press Ctrl+K (Cmd+K), or right-click it:

- **Run as administrator** (Windows).
- **Quit completely** closes its windows and ends what it keeps in the background, such as
  an app that hides beside the clock. One that asks about unsaved work stays open until you
  answer.
- **Restart** quits it and opens it again.
- **Force quit** ends it at once, for an app that hangs. Unsaved work is lost, so it asks
  for a second Enter.
- **Uninstall…** (macOS, Windows) starts its own uninstaller, or removes a Store app, after a second Enter.
  On macOS it is **Move to Trash**. It isn't there for what belongs to the system, or when
  the app came without an uninstaller.

Quitting is offered while the app runs.

## Settings

The gear at the right of the search field opens them, and every change applies at once.

| Page | What is there |
|---|---|
| General | Start at login, updates, web search and translation |
| Appearance | The theme, the accent colour and where Lamhix opens |
| Hotkeys | Every hotkey and short name, in one place |
| My Computers | What your computers share |
| Window Layout | Moving windows with the mouse, the gap between them, places of your own |
| AI, Clipboard, Snippets, Quicklinks, Extensions | A page for each of these |

To find one, type there: `dark mode`, `startup` or `gap` looks in every section, and in your
own snippets, quicklinks and hotkeys. Enter goes to the setting, where Enter changes it.

Lamhix opens where you put it: **Settings › Appearance › Place on the screen** shows it in its
own size, and you drag it there.

All of it is in `settings.toml` (`%APPDATA%\lamhix`, `~/Library/Application Support/lamhix`,
`~/.config/lamhix`), which you can also edit by hand; the settings screen keeps your
comments.

## In your own words

With an AI chosen in **Settings › AI**, type `do` and a space, then what you want, in any language.
You see the steps before anything happens: Enter on the first row does them all, Enter on one
of them does only that one. If something is missing, it asks: type your answer and press Enter.

| For example | It shows |
|---|---|
| `do put firefox on the left and turn the volume down` | Open Firefox: Left Half, Volume Down |
| `do dark theme and a blue accent` | Theme: System → Dark, Accent colour: Olive → Blue |
| `do open the clipboard history with alt v` | Its hotkey, and what had these keys until now |
| `do mute and lock the screen` | Toggle Mute, Lock Screen |
| `do start a 20 minute timer called tea` | Start a 20:00 timer |
| `do set the volume to 30` | Volume: 30% |

It opens and closes apps, puts their windows in place, opens websites and folders, starts
timers, opens and saves workspaces, runs Lamhix's own commands, and changes everything in the
settings: hotkeys, short names, snippets, quicklinks, extensions. Ctrl+Z (Cmd+Z) takes changed
settings back. Restarting, shutting down and emptying the trash ask once more.

To leave out the word, turn on **Settings › AI › Without typing “do”**. What you type then also
has a row that does it, first when it sounds like a request (`open firefox on the left`) and
below the web search when it doesn't. Nothing goes to the AI until you press Enter on that row.

A small model does this, because it is quick and costs little: Haiku for Claude, for example.
**Settings › AI › Model for do** chooses another one; the one that answers your questions stays
as it is. The AI gets what you typed, the names of your apps and what the options are set to. It
doesn't get your snippets, what you copied, or what your hotkeys open, and a text with a key in
it isn't sent at all.

## Hotkeys and short names

To reach something without searching for it, find it once and press Ctrl+K (Cmd+K):
**Set hotkey…** gives it a key that works in any app (Ctrl+Alt+V for the clipboard history,
say), as soon as you press it. A hotkey can also have two steps: Alt+O, let go, then W, so
one combination opens many things. For that, set Alt+O and then choose **Add a second
key…** (in the settings, **+ second key**). **Set short name…** puts it first when you type that name.
With a space after the name you go on typing there: call the clipboard history `h`, and
`h invoice` finds what you copied with that word. It is the same for every page, a quicklink
or a script that takes text.
**Settings › Hotkeys** has them all.

## Make it yours

- **Script commands:** any script (PowerShell, Python, shell, Node…) in Lamhix's `scripts`
  folder becomes a command. Type `scripts` to open the folder. See
  [Script commands](docs/script-commands.md).
- **The store:** type `store` and a space for extensions to add with one Enter: the weather,
  notes, a dictionary, Wikipedia, GitHub, npm, MDN, Rust crates. Each says which websites it
  goes to, and none can reach your files. Type `weather amman` before you have it, and Lamhix
  offers it. They are all in [lamhix/extensions](https://github.com/lamhix/extensions), where
  you can send in your own.
- **Your own extensions:** a folder with a small `extension.toml` and a few lines of
  JavaScript or TypeScript. Type its keyword and a space, and the results come from your
  code as you type. Lamhix runs it itself, the same on every system, and keeps it away from
  your files: it can reach only the websites it names. A program in any other language works
  too, without those limits. Type `extensions folder` for the place they go, with an
  example to start from. See [Writing an extension](docs/extensions.md).
- **Your language:** a file of words for apps, commands, currencies and the rest, which
  Lamhix reads beside English. See [Languages](docs/languages.md).

## Undo

Ctrl+Z (Cmd+Z) in Lamhix takes back what you just did there: a deleted clip, a cleared history,
a chat, a setting, a snippet, a hotkey, a workspace, an extension you removed, a timer you
cancelled. The word **Undo** at the bottom shows when there is something.

**Undo Last Change** does it from anywhere, for windows Lamhix moved and text it replaced too,
and can have a hotkey. For a text, select the new one first and the old one takes its place;
otherwise the old one is copied for you to paste. Type `undo` and a space for all changes of the
last day: Enter takes back the one you choose, without the others.

The list is only in memory. It is empty when Lamhix starts again, or once you choose **Clear this
list** in its actions (Ctrl+K). The file of a picture you deleted stays until then, or for a day,
so that it can come back.

## Moving and switching windows

**Move a window.** Click the window you want to move, open Lamhix, type where it should go
and press Enter. Two windows side by side: `left half` in one, `right half` in the other.

| Type | The window goes |
|---|---|
| `left half`, `right half`, `top half`, `bottom half` | To that half of the screen |
| `left third`, `center third`, `right third` | To a third of it, for wide screens |
| `left two thirds`, `right two thirds` | To two thirds, beside a window in the third left |
| `top left`, `bottom right` | To that corner, a quarter of the screen |
| `maximize`, `almost maximize`, `center` | Over the whole screen, nearly all of it, or to the middle |
| `next display` | To your other screen |
| `place window on grid` | Where you say, on a picture of the screen |
| `put window back` | To where it was before |

All of them are in **Settings › Hotkeys** under Window places: give the ones you use a hotkey
there, or add a ready set with one press. The same hotkey again goes on to the next size.

**With the mouse.** Choose the keys in **Settings › Window Layout**, such as Ctrl+Alt. Hold them over a
window and move the mouse to a side of the screen, a corner or the top: a shadow shows the
place, and the window goes there when you let go. It works on macOS, Windows, and Linux with
X11. [More](docs/windows.md).

**Switch to a window.** Type `w` and a space for a list of the open windows, then a part of
the title or the app's name, and Enter brings it to the front.

On Linux, tiling window managers such as i3, sway and Hyprland make a window float when you
move it, and GNOME needs a small extension first, which Lamhix offers to add:
[what differs between desktops](docs/linux.md#what-differs-between-desktops). On macOS both
need the Accessibility permission.

## Workspaces

A workspace is a set of windows that you open together, each in its place:

1. Open the apps you work with and put their windows where you like them.
2. Type `ws work` (or `جلسة شغل`) and press Enter. That saves them under the name “work”.
3. Any time later, after a restart too, type `work` and press Enter: Lamhix starts what isn't
   open and puts every window back in its place.

Make another one for games or studying, with any name. `ws` and a space lists them all, and
each can have a hotkey.

It remembers each window's app, display, place and size, the folder a File Explorer window
shows (its first tab), and the project open in VS Code, Cursor, VSCodium, Windsurf or Zed.
A browser opens, with the tabs it brings back itself. Minimised windows are left out, and
windows that aren't in the workspace stay as they are. Ctrl+K (Cmd+K) on a workspace saves
it again with the windows open now, renames or deletes it. On macOS, Lamhix needs the
Accessibility permission for this.

They are in `settings.toml` under `[workspaces]`, in percent of the display, so they fit
another resolution and come along to another computer.

## Copying between computers

Copy text, an image, a file or a whole folder on one computer, and paste it on the other. They
talk to each other directly over your network, encrypted: no account and no server.

**Connect them once.** On one, type `connect another computer`, press Enter, and Enter again
on **Connect another computer**: it shows a code of six digits. On the other, open the same
place, choose **Type a code** and type the six digits: that is all. Both need Lamhix and the
same network. Windows may ask whether Lamhix may use your network, and macOS asks once: allow
it. If it finds nothing, do it the other way round, with the code on the other computer. On a
network that keeps computers from finding each other, type the address of the one with the
code after it (`482 913 192.168.1.20`; typing `ip` in Lamhix there shows it).

**Then just copy.** The other computer's copies have a list of their own: type `clip ` and
press Tab. Nothing from there lands on your clipboard until you pick it. Then it is as if you
had copied it here: it is in this computer's list, and Ctrl+V pastes it again. **Paste from
Other Computer** pastes what you copied there last, and is worth a hotkey (Ctrl+K,
**Set hotkey…**).

What is sent, and what isn't:

- Text, up to 100,000 characters, and images, up to 40 MB.
- Files, and folders with everything in them, of any size. Only their names are sent when you copy them; the files come
  over when you paste them, so the computer they are on has to be on then. If that takes more
  than three seconds, Lamhix tells you when they are here and Ctrl+V (Cmd+V) pastes them. The
  list shows how far they are, Enter there stops it, and a connection that breaks for a moment
  is no problem. The other computer can only ask for files you copied. Links inside a folder
  are left out. What came over is kept for a day in the `received` folder beside Lamhix's data,
  so pasting it again takes no time, unless the files have changed since.
- Linux sends text and images, and pastes files from another computer as their paths.
- Copies that a password manager marks as secret are never sent, nor are the passwords
  Lamhix makes. A password that you select and copy as ordinary text looks like any other
  text, so it is. On Linux not every password manager marks them, so there sending is off
  until you turn it on.
- **Never from these apps**, in Settings › My Computers, keeps the copies of the apps you name.
- **Pause or Resume Sharing Copies** stops sending for as long as you want.
- What you copy while the other computer is off waits for it, up to a day, as long as Lamhix
  keeps running.

**Remove** beside a computer in the settings ends the connection on both and deletes its
copies. The encryption is the Noise protocol, which WireGuard is built on too, and the code
is checked with SPAKE2, so listening on the network doesn't give it away. The Rust libraries
that do this, `snow` and `spake2`, have had no formal audit.

## The same settings on your computers

With two of your computers [connected](#copying-between-computers), open **Share my settings**
in Settings › My Computers and choose what stays the same: snippets, quicklinks, hotkeys,
short names, pins, scripts, extensions, the theme and accent colour, the search engine and
translation. Each is chosen by itself, so the snippets can be the same everywhere and the
hotkeys differ. Do it first on the computer that is set up as you like it, then on the others.
From then on a change on one is made on the others; one that is off catches up when both are
on again.

- Choosing something removes nothing: what only one of them had goes to all. Of what they had
  differently, that of the computer where you chose it first counts.
- After that the newest change counts, removing something too. What is replaced or removed is
  kept in the `backups` folder beside `settings.toml`.
- A hotkey or a pin for an app that isn't on a computer waits there until it is.
- The hotkey of Lamhix itself, workspaces, the clipboard history and what you share stay each
  computer's own. So do scripts and extensions over 8 MB.
- Scripts and extensions are programs: whoever uses one of these computers can put them on the
  others. Choose those only between computers that are yours.

It goes straight from one to the other, encrypted, with no account.

## On another computer

Type `export settings` (or `نقل الإعدادات`) and save the file: your settings, snippets,
quicklinks, workspaces, hotkeys, pins, scripts and extensions are in it, and your clipboard
history is not. On the other computer type `import settings`, pick the file, look at what is in it and
press Enter. It works between Linux, macOS and Windows: apps are found again by their name.
What that computer already had and the file doesn't stays, and what was replaced is kept in
a `backups` folder beside its settings.

The file is plain text, snippets included, so mind who you send it to. And a file from
someone else can bring scripts and extensions, which are programs: only import one from
someone you trust.

## Building from source

```sh
git clone https://github.com/lamhix/lamhix
cd lamhix
cargo run --release -p lamhix
```

[CONTRIBUTING.md](CONTRIBUTING.md) says how to help, with or without Rust, and
[SECURITY.md](SECURITY.md) how to report a security problem. What you need for each system,
the layout of the code and the checks CI runs:
[docs/development.md](docs/development.md).

## License

[GPL-3.0-or-later](LICENSE). On Linux systems without an emoji font that works it shows
[Twemoji](crates/lamhix/resources/twemoji.md) (CC BY 4.0). The licenses of the libraries in it
go along with every release, in `THIRD-PARTY-LICENSES.txt`.
