# Asking an AI

Nothing goes to an AI until you add one in **Settings › AI**.

## Your AIs

**Add an AI** has these:

| | What it needs |
|---|---|
| **ChatGPT** | Your ChatGPT plan: choose **Continue with ChatGPT** and sign in in the browser |
| **OpenAI API** | A key from [platform.openai.com](https://platform.openai.com/api-keys) |
| **Claude API** | A key from [platform.claude.com](https://platform.claude.com/settings/keys) |
| **Claude Code** | Your Claude plan, through Claude's own program: **Install** gets it from claude.ai, then **Sign in** opens your browser. Lamhix never sees the sign-in |
| **Gemini** | A key from [aistudio.google.com](https://aistudio.google.com/apikey), which has a free tier |
| **Ollama** | [Ollama](https://ollama.com) on this computer with a model, such as `ollama pull gemma3`. Nothing leaves the computer |

Add as many as you use, such as Claude Code, the Claude API and ChatGPT together. Every list of
models has those of all of them, with where each is from: Sonnet of Claude Code uses your plan,
Sonnet of the Claude API your key. One that you didn't add is never asked for anything. **Remove**
beside one takes it out, with its key or sign-in.

**Model for questions** answers you, and **How long it thinks** is for the models that can be
told: longer is better at hard questions, shorter answers sooner. **Model for do** turns
[what you want done](../README.md#in-your-own-words) into steps, and may be of another AI. A
conversation says at the top which model answers, and both can be changed below it without
going to the settings.

## A question

Type it and press Enter on **Ask**. A question is offered first when what you type reads like
one; begin with `ai ` to ask anything else.

| Key | In a conversation |
|---|---|
| Type, then Enter | Ask more |
| Enter | Copy the answer; stop it while it is being written |
| Drag over a text, or double-click a word, then Ctrl+C (Cmd+C) or Enter | Copy only that |
| Ctrl+V (Cmd+V) | Add a copied picture or file to the question |
| Ctrl+S (Cmd+S), or **Screen** below the chat | Drag over a part of the screen, and it goes with the question |
| Ctrl+N (Cmd+N) | A new chat |
| Ctrl+F (Cmd+F) | Find a chat by a word in it |
| Tab, Shift+Tab | The next or previous chat in the list |
| Right-click on a chat in the list | Rename, pin or delete it |
| Ctrl+K (Cmd+K) | Paste the answer where you were typing, another model, a file, rename, pin or delete the chat |
| ↑ ↓ | Scroll |
| Esc, or the arrow at the top | Back to the search |

The buttons under an answer ask for a shorter, friendlier or simply another one, or have
**another model** answer the same question. That model goes on with this chat; the others keep
yours.

Your conversations are in a list on the left. Several can be answered at once: a dot marks
the ones that are still being written, also while Lamhix is hidden. To come back to them,
click the bubble beside the settings, or type `ai` and press Enter.

The last 50 are kept, pinned ones before others, on this computer, in `chats.json` beside the clipboard history, with the
text you selected for a command. Turn off **Keep conversations** in Settings › AI to delete
the saved ones and keep new ones only until Lamhix closes.

## Files and the screen

A question can have pictures, PDFs and text files with it, up to 20 MB: press **+ File** under
the conversation, paste them, or choose **Ask AI about it** in the actions (Ctrl+K, Cmd+K) of a
file or of a copied picture. Ollama needs a model that sees for pictures, and takes no PDFs.

**AI Screen** lets you drag over a part of the screen and ask about that: an error, a chart, a
text in a language you don't read. Type `ai screen`, or give it a hotkey for any app in Settings › Hotkeys. On
sway and Hyprland it needs `slurp` and `grim`.

## The web

**Web** under a conversation lets the AI search the web for what it can't know, such as today's
news. The pages it used are below the answer; a click opens one. It stays on until you turn it
off, and works with all but Ollama. With a key, the provider may charge for searches.

## The text you selected

Select text in any app and press the hotkey of **AI on Selected Text**: they show with
the text above them. Pick one, or type what you want done with it in your own words. You choose
the hotkey in Settings › Hotkeys. Without one, type `ai on` in Lamhix. Nothing shows by itself
when you select text.

| Command | What you get |
|---|---|
| Fix Spelling and Grammar, Make Shorter, Make Friendlier, Make More Formal, Translate Selected Text | The new text. Enter puts it in the place of the old one |
| Summarize, Explain This | An answer to read |

You see the answer before anything is replaced, with what was taken out in red and what came
in in green when only some words changed. You can ask for changes first: “shorter”, “without
the last line”.

Each command can have a model of its own, in Settings › AI: a quick one for spelling, say, and
a better one for translations, also of another AI that you added. Each can have a hotkey too, under **AI** in Settings › Hotkeys,
as can your chats, **AI Screen**, **AI on Selected Text** and **Write With AI**.

With nothing selected, the same hotkey writes something new: say what you need, such as “an
apology for being late”, and Enter puts it where your cursor is. **Write With AI** does the
same from the search.

Your own are in Settings › AI too, or in `settings.toml`:

```toml
[ai_commands]
"Reply politely" = "Write a short, polite reply to this message."
"Find the bug" = "show: Say what is wrong in this code."
```

The answer of one that begins with `show:` is only for reading.

On Linux the selection is read without copying it. On Windows nothing is read from a
terminal, where Ctrl+C would stop what runs. On macOS it needs the Accessibility permission,
as pasting does.

## What is sent

Your question, or the text you selected, with what was said before in that conversation: to
the AI whose model you chose for it, and to nobody else. It sees only the files and the part of the screen that
you add to a question, and it can't do anything on your computer: it only writes text. Pictures
that you paste or take of the screen are kept with their chat and deleted with it.

Keys and sign-ins are kept with the system's passwords (Keychain, Windows Credential Manager,
the Secret Service on Linux). On a Linux desktop without one they are in a file that only you
can read. They are never in `settings.toml`, in an export, or on your other computers.
