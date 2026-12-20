# Script commands

Any script can be a Lamhix command. Put it in the `scripts` folder beside `settings.toml`
(`%APPDATA%\lamhix\scripts`, `~/Library/Application Support/lamhix/scripts`,
`~/.config/lamhix/scripts`) and start it with a few comment lines. The next time Lamhix
opens, it is there.

Type **Open Script Commands Folder** in Lamhix (or Settings › Extensions › Script commands)
to open the folder; the first time it is made with two examples to copy.

## Your first one

1. In Lamhix, type `scripts` and pick **Open Script Commands Folder**.
2. Make a file there, for example `date.ps1` on Windows (in Notepad, set *Save as type* to
   *All files* so it isn't saved as `date.ps1.txt`) or `date.sh` on macOS and Linux:

   ```powershell
   # @lamhix.title Copy Today's Date
   # @lamhix.icon 📅
   # @lamhix.output copy
   Get-Date -Format "yyyy-MM-dd"
   ```

   ```sh
   #!/usr/bin/env bash
   # @lamhix.title Copy Today's Date
   # @lamhix.icon 📅
   # @lamhix.output copy
   date +%F
   ```

3. Open Lamhix and type `date`: Enter copies today's date. New and changed scripts show up
   the next time Lamhix opens, with no restart.

## The header

```sh
#!/usr/bin/env bash
# @lamhix.title Say Hello
# @lamhix.description Greets someone
# @lamhix.icon 👋
# @lamhix.argument Name
# @lamhix.output show
# @lamhix.keywords hello, hi
echo "Hello, ${1:-there}!"
```

| Line | Meaning |
|---|---|
| `@lamhix.title` | **Required.** The command's name in search. Files without it are ignored, so helpers can share the folder. |
| `@lamhix.description` | Shown under the title. |
| `@lamhix.icon` | An emoji for the row. |
| `@lamhix.keywords` | More names to find it by, separated by commas. The first is also what is typed before an argument. |
| `@lamhix.argument` | It takes text: type its name, a space and the text (`hello Sam`). The text is the script's first argument and is also in `LAMHIX_ARGUMENT`. Picking the command without text fills in its name, ready for the text. |
| `@lamhix.output` | What happens to what it prints: `silent` (the default: just run it), `show` (each line becomes a row; Enter copies one), `copy` (to the clipboard, with a notification) or `paste` (where you were typing). |

Any comment style works: `#`, `//`, `--`, `::`, `REM`, `'`. Only the first 40 lines are read.

## Languages

| Extension | Run with |
|---|---|
| `.ps1` | Windows PowerShell (output in UTF-8, so Arabic and emoji come through); `pwsh` elsewhere |
| `.bat`, `.cmd` | `cmd` (Windows) |
| `.py` | `python` (Windows), `python3` |
| `.js`, `.mjs` | `node` |
| `.rb` | `ruby` |
| `.sh`, `.bash`, `.zsh` | `bash` / `zsh` (macOS, Linux) |
| `.exe`, or a file with no extension marked executable | run directly |

Scripts run in their own folder, in the background, with no console window. If one fails,
its first error line is shown as a row (`show`) or in a notification.

## Ideas

- `output copy`: a UUID, today's date in a format you like, your IP address.
- `output show`: the weather from a web API, the git status of a project, disk space.
- `argument` + `output paste`: turn text into a slug, look up a word in a dictionary.
- `silent`: start your work apps and a dev server, empty the Downloads folder, switch audio
  output.
