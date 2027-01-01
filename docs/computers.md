# Your computers

Copy on one and paste on the other, keep their settings the same, or take everything to a new one.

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

With two of your computers [connected](computers.md), open **Share my settings**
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
