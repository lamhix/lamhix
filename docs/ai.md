# Asking an AI

Nothing goes to an AI until you choose who answers, in **Settings › AI**.

## Who answers

| | What it needs |
|---|---|
| **ChatGPT** | Your ChatGPT plan: choose **Continue with ChatGPT** and sign in in the browser |
| **OpenAI** | A key from [platform.openai.com](https://platform.openai.com/api-keys) |
| **Claude** | A key from [platform.claude.com](https://platform.claude.com/settings/keys) |
| **Claude Code** | The `claude` program on this computer, signed in. It answers with your Claude plan, and Lamhix never sees the sign-in |
| **Gemini** | A key from [aistudio.google.com](https://aistudio.google.com/apikey), which has a free tier |
| **Ollama** | [Ollama](https://ollama.com) on this computer with a model, such as `ollama pull gemma3`. Nothing leaves the computer |

You can set up several and change who answers at any time. Each has its own model, also in
the settings.

## A question

Type it and press Enter on **Ask**. A question is offered first when what you type reads like
one; begin with `ai ` to ask anything else.

| Key | In a conversation |
|---|---|
| Type, then Enter | Ask more |
| Enter | Copy the answer; stop it while it is being written |
| Ctrl+K (Cmd+K) | Paste the answer where you were typing, start a new question, change who answers |
| ↑ ↓ | Scroll |
| Esc | Back to the search |

The answer goes on while Lamhix is closed. Type `ai` and a space to come back to the last
conversation. Conversations are not saved: closing Lamhix for good forgets them.

## The text you selected

Select text in any app, open Lamhix and type what to do with it:

| Command | What you get |
|---|---|
| Fix Spelling and Grammar, Make Shorter, Make Friendlier, Make More Formal, Translate Selected Text | The new text. Enter puts it in the place of the old one |
| Summarize, Explain This | An answer to read |

You see the answer before anything is replaced, and can ask for changes first: “shorter”,
“without the last line”. Give the ones you use a hotkey: Ctrl+K (Cmd+K), **Set hotkey…**.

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
