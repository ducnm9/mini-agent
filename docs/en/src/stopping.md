# Stopping the agent: Esc Esc

When the agent is heading the wrong way, looping, or a command takes too long:

1. Press **Esc** → `[Esc lần nữa để dừng]` ("press Esc again to stop").
2. Press **Esc** again within 2 seconds → `⏹ đã dừng — gõ tiếp để chat` ("stopped — keep typing to chat").

This works at any moment: while the model is thinking or answering, while a shell command
runs (its child processes are stopped too), while sub-agents run, or while a `[y/N]`
question waits. Then **just keep chatting** — the conversation is kept, so you can say
"don't touch that file, do it another way" right away.

- **Ctrl-C** does the same; one press is enough.
- What you type while the agent works is not lost: it is waiting in the prompt when the
  agent finishes or stops.
- Stopping does **not** stop background servers — use `/jobs stop` (see [section 8](jobs.md)).
- ⚠️ **Don't use Ctrl-Z**: it only *suspends* the agent (zsh says `suspended`) and the process
  stays around. If you pressed it, type `fg` to go back, or `kill %1` to end it.
