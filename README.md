<div align="center">

<img src="assets/lamhix-256.png" width="112" alt="Lamhix">

# Lamhix

**A launcher that opens before you finish pressing the key.**

One hotkey, one box: your apps, files, windows, clipboard, AI and answers.<br>
Native on Linux, macOS and Windows, written in Rust. No account, no telemetry.

[![Latest release](https://img.shields.io/github/v/release/lamhix/lamhix?label=download&color=6b7a3a)](https://github.com/lamhix/lamhix/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-6b7a3a)](LICENSE)
![Linux, macOS, Windows](https://img.shields.io/badge/Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-native-444)

[Install](#install) · [What you can type](#what-you-can-type) · [Docs](https://lamhix.com/docs/) · [Extensions](https://store.lamhix.com) · [What's new](CHANGELOG.md)

<a href="https://youtu.be/_pRmqv6nKw4"><img src="https://lamhix.com/img/lamhix.webp" width="720" alt="Lamhix opens with Alt and Space, finds an app, answers a question, fixes a text and brings back four windows"></a>

[Watch the demo](https://youtu.be/_pRmqv6nKw4), two minutes, or [what is new in 0.3](https://youtu.be/cS316th450c), a minute and a quarter

</div>

## Why Lamhix

- **Fast.** 10-20 ms from the hotkey to the window, less than the key takes to come back up, and
  a fifth of a millisecond for a search. No web view: it is drawn on the GPU with
  [GPUI](https://github.com/zed-industries/gpui), the framework behind the Zed editor.
- **Light.** Under 2 MB of memory while it waits in the background on Windows.
- **Everything built in.** Calculator, currencies, emoji, clipboard history, snippets, text from
  the screen, window layouts, timers and converting files, with nothing to add first.
- **Yours.** What it remembers stays on your computer, and nothing goes to an AI until you choose
  one. [What it keeps and what it sends](https://lamhix.com/privacy/).
- **Speaks your language.** Commands, settings and cities in 18 languages beside English, all on at
  once: `bloquear`, `锁屏` and `قفل` lock the screen. Typed with the wrong keyboard on? `срщьу`
  finds Chrome too.

<table>
<tr>
<td width="50%"><img src="docs/screenshots/ask.png" alt="The question why is the sky blue, answered in the same box"></td>
<td width="50%"><img src="docs/screenshots/rewrite.png" alt="The spelling of a selected text, fixed: the old words in red, the new ones in green"></td>
</tr>
<tr>
<td><b>Ask an AI in the same box.</b> Use the ChatGPT plan or Claude Code you have, a key, or Ollama on your own computer, and several of them together. <a href="docs/ai.md">More</a></td>
<td><b>Fix the text you selected.</b> Its spelling, shorter, friendlier or translated, in any app. You see what changes before it does. <a href="docs/ai.md">More</a></td>
</tr>
<tr>
<td><img src="docs/screenshots/clip.png" alt="The clipboard history with an image, a text and two files"></td>
<td><img src="docs/screenshots/convert.png" alt="Hills.png turned into Hills.jpg, 87 percent smaller"></td>
</tr>
<tr>
<td><b>Copy here, paste there.</b> Text, images, files and folders you copied, also on your other computer: straight over your own network, encrypted. <a href="docs/computers.md">More</a></td>
<td><b>Turn a file into another.</b> Photos, videos, sound, tables, Word and PDF, or smaller than the size you say. No file leaves your computer. <a href="docs/converting.md">More</a></td>
</tr>
<tr>
<td><img src="docs/screenshots/snap.png" alt="A window on its way to the left half of the screen, with Ctrl and Alt held"></td>
<td><img src="docs/screenshots/workspace.png" alt="The workspace called work, with an editor, a browser and a chat"></td>
</tr>
<tr>
<td><b>Every window in its place.</b> By name, with a hotkey, or with the mouse while you hold two keys. <a href="docs/windows.md">More</a></td>
<td><b>Your whole desk in a word.</b> Save your open windows as a workspace, and its name opens them all again, each where it was. <a href="docs/windows.md#workspaces">More</a></td>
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

| Type | Get |
|---|---|
| A few letters of an app's name | The app; the ones you open often rise to the top |
| `f invoice`, `fo photos` | Files, or folders, by name |
| `(2^10 + 24) * 3`, `5 km to mi`, `100 usd to eur` | The answer; Enter copies it |
| `time in tokyo`, `timer 25m tea` | The time there, or a timer with a notification |
| `why is the sky blue?` | An answer from your AI, in the same box |
| `fix spelling`, `summarize` | The text you selected in any app, rewritten or in short |
| `clip ` | What you copied before; Tab shows your other computer's |
| `screen text` | Drag over any part of the screen, and the text in it is copied |
| `to jpg`, `under 10 mb`, `merge pdf` | The files you selected, converted |
| `left half`, `w report`, `ws work` | Place a window, switch to one, save or open a workspace |
| `tr hello to spanish`, `yt rust`, `jira 123` | Translate, search a site, open a link of your own |
| `:fire`, `#ff8800`, `uuid`, `password 24` | Emoji, colours, small tools |
| `;sig` in any app | Your snippet called sig (Linux with X11, macOS, Windows) |
| `kill chrome`, `port 3000`, `lock`, `dark mode` | Your computer |
| `store ` | Extensions to add with one Enter |

Ctrl+K (Cmd+K) shows what else you can do with a result, such as giving it a hotkey or a short
name, and Ctrl+Z (Cmd+Z) takes back what you last did.
[Everything you can type, every key and setting](docs/using.md).

## Copying between computers

Connect two computers once, with a code of six digits. What you copy on one is then ready on the
other, and your snippets, hotkeys and extensions can be the same on both. They talk straight to
each other over your own network, encrypted: no account and no server.
[How it works, and what is never sent](docs/computers.md).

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

## Docs

| | |
|---|---|
| [lamhix.com/docs](https://lamhix.com/docs/) | Every feature, with a short film of it |
| [Using Lamhix](docs/using.md) | All you can type, the keys, the settings, hotkeys and undo |
| [Asking an AI](docs/ai.md) | Who can answer, commands for selected text, what is sent |
| [Converting files](docs/converting.md) | Every kind it knows |
| [Windows and workspaces](docs/windows.md) | Every place, the mouse, what differs between desktops |
| [Your computers](docs/computers.md) | Copying between them, the same settings, moving to a new one |
| [Linux](docs/linux.md) | Distributions and desktops, side by side |
| [Languages](docs/languages.md) | The 18 languages and 37 keyboards, and adding yours |
| [Extensions](docs/extensions.md), [script commands](docs/script-commands.md) | Writing your own |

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
