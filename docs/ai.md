# Asking an AI

Nothing goes to an AI until you choose who answers, in **Settings › AI**.

## Who answers

| | What it needs |
|---|---|
| **ChatGPT** | Your ChatGPT plan: choose **Continue with ChatGPT** and sign in in the browser |
| **OpenAI** | A key from [platform.openai.com](https://platform.openai.com/api-keys) |
| **Claude** | A key from [platform.claude.com](https://platform.claude.com/settings/keys) |
| **Claude Code** | Your Claude plan, through Claude's own program: **Install** gets it from claude.ai, then **Sign in** opens your browser. Lamhix never sees the sign-in |
| **Gemini** | A key from [aistudio.google.com](https://aistudio.google.com/apikey), which has a free tier |
| **Ollama** | [Ollama](https://ollama.com) on this computer with a model, such as `ollama pull gemma3`. Nothing leaves the computer |

You can set up several and change who answers at any time. Each has its own **Model** and
**Effort**, also in the settings: a higher effort thinks longer and is better at hard
questions, a lower one answers sooner. It shows for the models that can be told. A
conversation says at the top which model answers.

## A question

Type it and press Enter on **Ask**. A question is offered first when what you type reads like
one; begin with `ai ` to ask anything else.

| Key | In a conversation |
|---|---|
| Type, then Enter | Ask more |
| Enter | Copy the answer; stop it while it is being written |
| Ctrl+N (Cmd+N) | A new chat |
| Tab, Shift+Tab | The next or previous chat in the list |
| Ctrl+K (Cmd+K) | Paste the answer where you were typing, change who answers, delete the chat |
| ↑ ↓ | Scroll |
| Esc | Back to the search |

Your conversations are in a list on the left. Several can be answered at once: a dot marks
the ones that are still being written, also while Lamhix is hidden. To come back to them,
open **AI Chats**, or type `ai` and a space.

The last 50 are kept on this computer, in `chats.json` beside the clipboard history, with the
text you selected for a command. Turn off **Keep conversations** in Settings › AI to delete
the saved ones and keep new ones only until Lamhix closes.

## The text you selected

Select text in any app and press the hotkey of **AI on Selected Text**: they show with
the text above them. Pick one, or type what you want done with it in your own words. You choose
the hotkey in Settings › AI. Without one, type `ai on` in Lamhix. Nothing shows by itself
when you select text.

| Command | What you get |
|---|---|
| Fix Spelling and Grammar, Make Shorter, Make Friendlier, Make More Formal, Translate Selected Text | The new text. Enter puts it in the place of the old one |
| Summarize, Explain This | An answer to read |

You see the answer before anything is replaced, and can ask for changes first: “shorter”,
“without the last line”. Give the ones you use most a hotkey of their own: Ctrl+K (Cmd+K), **Set hotkey…**.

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
the one you chose, and to nobody else. It can't see your files, your clipboard or your screen,
and it can't do anything on your computer: it only writes text.

Keys and sign-ins are kept with the system's passwords (Keychain, Windows Credential Manager,
the Secret Service on Linux). On a Linux desktop without one they are in a file that only you
can read. They are never in `settings.toml`, in an export, or on your other computers.
