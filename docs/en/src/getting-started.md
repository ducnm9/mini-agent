# Getting started

Always `cd` into your project first: the agent works **in the current directory**.

**Ask once and exit (one-shot):**

```bash
mini-agent "read src/main.rs and summarize what it does"
```

**Keep chatting (REPL)** — the main way to use it:

```bash
mini-agent
```

```
mini-agent · openai · model=qwen/qwen4-35b-a3b · ctx=32k (auto) · think=low · …
[1.7k/32k] › add a /health route that returns "ok", then run the tests
```

The `[1.7k/32k]` in the prompt is **context used / budget**. When the left number gets
close to the right one, the agent compacts on its own — see [section 11](context.md).

While it works you will see:

| Line | Meaning |
|---|---|
| `💭 …` (dimmed) | the model is thinking |
| `⚙ read_file({"path":"src/app.rs"})` | the agent calls a tool |
| `? Run: cargo test [y/N/a=always]` | the agent asks permission — you answer |
| `⏳ 12s · <latest output line>` | a command is running |
| `↳ exit 0 · 4.1s` | the command finished |
| `[📎 …]` | a file / image was attached |

Exit with **Ctrl-D** or `/quit`.

> The agent's own status messages are in Vietnamese (e.g. `⏹ đã dừng` = "stopped").
> You can talk to the model in any language.
