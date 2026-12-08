# Typing in the REPL

| Key / syntax | Effect |
|---|---|
| **Enter** | send |
| **Tab** | suggestion menu: `/…` commands, values for `/think` `/model`, file names after `@` |
| **↑ / ↓** | earlier inputs (kept between sessions) |
| **Ctrl-R** | search earlier inputs |
| **Ctrl-A / Ctrl-E** | start / end of line |
| **Ctrl-W** | delete a word |
| **Ctrl-C** | while typing: clear the line. While the agent works: stop (same as Esc Esc) |
| **Esc Esc** | stop what the agent is doing — see [section 5](stopping.md) |
| **Ctrl-D** | exit |

**Mention a file with `@`** — its content goes into your message:

```
› @Cargo.toml what is the package name?
› explain @src/main.rs and @README.md
› @main.rs which function handles errors?     ← a bare name is searched for in the project
```

Type `@` plus a few letters, then **Tab** to pick from a list.

**Drag and drop** — drag a file from Finder onto the terminal window; the terminal pastes
its path into your line. Type your question and press Enter:

```
› /Users/me/Desktop/Screenshot\ 2026-12-08\ at\ 10.15.32 AM.png what is this error?
[📎 ảnh /Users/me/Desktop/Screenshot 2026-12-08 at 10.15.32 AM.png]
```

Images are sent as images; other files are inserted like `@file`. Works with Terminal.app,
iTerm2, Ghostty and VS Code.

**Pasting several lines** (a log, some code) — the whole block stays in the input box
instead of being sent line by line. Press Enter to send.
