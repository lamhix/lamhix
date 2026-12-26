# Themes

Type `theme` and a space in Lamhix, go to one with the arrow keys and press Enter. Lamhix
stays open, so you can try one after another. **System**, **Dark** and **Light** are its own
colours, with the accent colour from the settings.

These are built in: Catppuccin, Dracula, Everforest, Gruvbox, Nord, Rosé Pine, Solarized and
Tokyo Night. Those with a dark and a light side follow your system as it changes.

## Make your own

Type `open themes folder` and press Enter. The first time there is an example in it,
`my-theme.toml`. Three colours are enough:

```toml
name = "Deep Sea"

[dark]
background = "#0b1d2a"
text = "#d6e6f2"
accent = "#4fd1c5"
```

Save the file and open Lamhix: `theme deep sea` finds it. Later changes to the file show the
next time Lamhix opens.

A `[light]` part takes the same colours, for when your system is light. With only one of the
two, the theme always looks like that.

The rest is made from the three, so that it can be read. You can choose each yourself:

| Name | What it colours |
|---|---|
| `background` | The window |
| `text` | What you type, and the names of results |
| `accent` | The selected row, the letters that match, the cursor and the logo |
| `muted` | Second lines, hints, and the rest of a name offered as you type |
| `faint` | The quietest text |
| `raised` | Behind icons |
| `warning` | What asks for a second Enter |
| `opacity` | From 0.3 to 1: how much of the desktop behind the window is hidden |

Colours are written `"#4fd1c5"` or `"#4dc"`. When a file has a mistake, `theme` and a space
says so, with the line it is in.

## Themes of the Zed editor

A theme file of [Zed](https://zed.dev) works as it is: put its `.json` in the folder, and every
theme in it is there. Lamhix takes the colours of Zed's command palette.

## Share one

A theme is one file. Send it, and whoever gets it puts it in their themes folder. It holds
colours and nothing else, so it can't do any harm. `export settings` takes your themes along
to your other computer.

## Add one to Lamhix

The built-in ones are in `crates/lamhix-core/themes`, and `BUILT_IN` in
`crates/lamhix-core/src/themes.rs` lists them. A test checks that their text can be read on
their background.
