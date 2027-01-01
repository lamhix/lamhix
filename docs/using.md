# Using Lamhix

All you can type, the keys, the settings and what you can do with what you find. The same, with
a short film of each, is at [lamhix.com/docs](https://lamhix.com/docs/).

## Find and open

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

## Answers

| Type | Get |
|---|---|
| `(2^10 + 24) * 3`, `sqrt(2)`, `2*pi` | The answer on top; Enter copies it |
| `5 km to mi`, `72 f in c`, `1.5 gb to mb`, `90 min to h` | Unit conversion |
| `100 usd to eur`, `50 دينار بالدولار` | Currency conversion with daily rates |
| `now`, `1700000000`, `time in tokyo`, `الوقت في دبي`, `days until 2028-01-01` | Time answers |
| `:fire`, `:thumbsup`, `:قلب` | Emoji, Enter pastes it where you were typing |
| `#ff8800`, `rgb(…)`, `hsl(…)` | The colour in every format, with a swatch |
| `tr hello`, `tr hello to spanish`, `ترجم مرحبا` | Google Translate, into the language of your system or keyboard, the one you choose in the settings, or the one you name; pasted text keeps its lines |
| `uuid`, `password 24`, `ip` | Generate or look up; Enter copies |
| `b64 …`, `urlencode …`, `json {…}`, `sha256 …`, `case my text`, `count …` | Encode, format, hash, change case, count. Typed alone they use the last copied text |

## Convert files

Select files in your file manager, or copy them. The copy is beside the original, with how much
smaller it is, and nothing leaves your computer. [More](converting.md).

| Type | Get |
|---|---|
| `to jpg`, `to mp4`, `to csv` | Photos, videos, sound, subtitles, Excel tables, Word and PDF as another kind, several at once |
| `compress`, `under 10 mb`, `to mp4 under 25 mb` | Smaller, or no larger than you say |
| `extract audio`, `to gif`, `images to pdf`, `merge pdf`, `split pdf`, `remove location` | The sound of a video, a GIF of it, one PDF of pictures, PDFs joined or split, photos without where they were taken |

## Ask an AI

Add one or several in Settings › AI: your ChatGPT plan, Claude Code, a key for OpenAI, Claude or
Gemini, or Ollama on your own computer. Until then nothing is sent.
Each model says which of them it is from. [More](ai.md).

| Type | Get |
|---|---|
| `ai` | Your chats with it |
| `ai screen`, or its hotkey | Drag over any part of the screen, and ask about it |
| `why is the sky blue?`, `ai three names for a cat` | The answer in the same box; type on to ask more, Enter copies it |
| `fix spelling`, `make shorter`, `make friendlier`, `translate selected` | The text you selected in any app, rewritten; Enter puts it in the place of the old one |
| `summarize`, `explain this` | What the selected text says, in short or in simple words |

## Copy, paste and type

| Type | Get |
|---|---|
| `clip `, then Tab | The text, images, files and folders you copied on your [other computer](computers.md) (Linux, macOS, Windows) |
| `clip ` (or `حافظة `) | Clipboard history: the text, images, files and folders you copied, with a preview; Enter pastes, Ctrl+K pins what you want to keep (what a password manager marks as secret is left out, and Settings › Clipboard turns it off) |
| `screen text` (or `نص من صورة`), or its hotkey | Drag over any part of the screen and the text in it is copied: error messages, videos, pictures. Arabic too, and nothing leaves your computer |
| `;` and your snippets | Saved text pasted where you were typing, with `{date}`, `{clipboard}`… |
| `;sig` in any app | Turns into your snippet called sig as you type, no launcher needed (Linux with X11, macOS, Windows) |
| `fix layout` (or `لغة غلط`), or its hotkey | Text you selected in any app, typed with the wrong layout on, turns into what you meant: `hgsghl` becomes السلام, and `ؤاقخةث` becomes chrome |

## Windows

| Type | Get |
|---|---|
| `ws work`, `جلسة شغل` | Save the open windows as “work”, then bring them all back, each in its place |
| `w `, `w report` | Switch to an [open window](windows.md) |
| `left half`, `center third`, `نص يمين`, `تكبير` | [Move the window](windows.md) you were in |

## Your computer

| Type | Get |
|---|---|
| `timer 25m tea`, `مؤقت ١٠ دقائق` | A timer with a notification; `timer` lists and cancels them |
| `kill chrome`, `port 3000` | End a program, or whatever listens on a port |
| `lock`, `sleep`, `restart`, `قفل`, `إطفاء` | System commands (the risky ones ask for a second Enter) |
| `volume up`, `mute`, `dark mode`, `الوضع الليلي` | Sound and light / dark appearance |

## Other languages

| Type | Get |
|---|---|
| `ؤاقخةث`, `срщьу` | Chrome: what you typed with the wrong keyboard layout on ([37 languages](languages.md), such as Arabic, Russian, Greek, Ukrainian, Persian, Hindi, Thai and Korean) |
| `bloquear`, `redémarrer`, `锁屏`, `قفل`, `٣ × ٤` | Apps, commands, settings, timers, currencies, cities and emoji in [18 languages](languages.md) beside English, with or without accents, and Arabic digits in maths ([add yours](languages.md)) |

## Keys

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
own size, and you drag it there. Two lines show the middle of the screen: Lamhix is pulled to
them and slides along, until you drag it clearly away. Pull an edge or a corner to make it
larger; **Usual place** brings back both, the place and the size.

All of it is in `settings.toml` (`%APPDATA%\lamhix`, `~/Library/Application Support/lamhix`,
`~/.config/lamhix`), which you can also edit by hand; the settings screen keeps your
comments.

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
