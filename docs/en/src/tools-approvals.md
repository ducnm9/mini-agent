# What the agent can do, and when it asks you

| Tool | Does | Asks first? |
|---|---|:---:|
| `read_file` | read a file (large files in parts) | no |
| `list_dir` | list a directory | no |
| `write_file` | create / write a file — **only inside the current directory** | yes |
| `edit_file` | change part of a file — **only inside the current directory** | yes |
| `run_bash` | run a shell command | yes |
| `job` | read / stop background processes | no |
| `spawn_agent` | hand a task to a sub-agent ([section 12](sub-agents.md)) | no |

When the agent asks:

```
? Run: cargo test [y/N/a=always]
```

- `y` — allow this once.
- `n` or Enter — refuse; the agent is told and tries another way.
- `a` — allow **this kind of tool** for the rest of the session (e.g. `a` on `run_bash` stops
  the shell questions).
- **Esc Esc** — stop the whole turn.

**Fewer questions:** add `"auto_approve": ["write_file", "edit_file"]` to the config. That
is safe because those two tools cannot write outside the project directory. Adding
`"run_bash"` stops the shell questions too, but is **less safe**: `run_bash` can run any
command, anywhere. `--yolo` (or `/yolo`) approves everything — use it only when you trust
both the task and the model.
