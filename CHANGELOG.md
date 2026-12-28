# What's new in Lamhix

A change that people notice adds its line under Next, in the same pull request. The next
release takes them as its notes.

## Next

- **A click outside closes it, every time.** On macOS it stayed open when you opened it from Finder or the Dock, and on Linux with i3 after a click on the desktop or on the window you were in.
- **Clipboard history from the start.** On Linux and macOS too, Lamhix now keeps what you copy without being asked to: type `clip` and a space. What a password manager marks as secret is left out, and **Settings › Clipboard** turns it off.
- **Everything macOS asks for, on one page.** The welcome tour starts with it: a button for each permission, and Lamhix comes back for the next one by itself. To see it again, type `permissions`.
- **A slow copy is kept too.** On macOS, what an app took a moment to put on the clipboard was sometimes missing from the clipboard history and on your other computers.

## 0.2.0

- **Copy on one computer, paste on another.** Pair two computers on the same network with a six-digit code. Text, images, files and folders go straight from one to the other, encrypted. Linux sends text and images.
- **The same settings on your computers.** Snippets, quicklinks, hotkeys, pins, scripts and extensions stay the same on the computers you paired, with no account. You choose which of them, in Settings › My Computers.
- **Workspaces.** Save the open windows under a name, and bring them all back in their places.
- **Clipboard history keeps images and files.** With a preview, and pinning. On Linux it keeps text and images.
- **Copy text from the screen.** Drag over any part of it. Arabic works too, and nothing leaves the computer. On Linux it uses Tesseract.
- **Ask in your own language.** Commands, settings, timers, currencies and cities in 18 languages beside English, such as Spanish, French, German, Arabic, Chinese, Japanese and Korean.
- **Fix the wrong keyboard layout.** Select what you typed, and Lamhix types it again in the other language. It knows 37 keyboards and takes the ones you have.
- **Translate into any language.** `tr hello` goes into yours, and `tr hello to spanish` into the one you name.
- **Quit, restart, force quit and uninstall apps.** From the actions menu: Ctrl+K, or Cmd+K on a Mac. Uninstalling is for macOS and Windows.
- **Your own hotkeys and short names.** For any app, command, snippet or script, with a second key if you like: Alt+O, then W.
- **The rest of the name as you type.** It stands faintly after your letters: Tab or the right arrow takes it.
- **Search folders.** Type `fo` and part of a name.
- **An extension store.** Type `store` and a space: the weather, notes, Wikipedia and Rust crates install with one Enter. Each says which websites it goes to.
- **Extensions in JavaScript.** One file works on every system with nothing to install, and Lamhix keeps it away from your files: it reaches only the websites it names.
- **Move to another computer.** Export Settings puts your settings, snippets, hotkeys and scripts in one file, and Import Settings brings them back.
- **Window switching and layouts on Linux and macOS.** Switch between open windows, close them, and move them to a half or a third of the screen.
- **Snippets in any app on Linux with X11.** Type `;sig` and it turns into your signature.
- **More of Linux.** Hotkeys and pasting on Wayland: GNOME, KDE, sway and Hyprland. The installer sees which distribution and desktop you have and says what is left to do. Tested on Ubuntu, Debian, Fedora, Arch, Manjaro, openSUSE and Omarchy.
- **One line to install on Linux.** It downloads the latest release, checks its signature, installs it for you only, and says what is left to do on your distribution and desktop.
- **Allow it once on a Mac.** The app is signed with one certificate now, so what you allowed stays allowed after an update. The disk image shows the steps, and Lamhix names the settings page as your macOS does.
- **Safer updates.** From this version on, Lamhix installs only updates signed with its own key.
- **More care with your data.** Copies marked as private stay out of the history, and a mistake in the settings file no longer turns on what you turned off.
