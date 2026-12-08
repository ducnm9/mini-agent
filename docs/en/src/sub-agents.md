# Parallel sub-agents

For work that means reading many files, or commands with long output, the main agent can
hand the job to **sub-agents**: each has its own context and returns only a short summary
with `file:line`. That keeps the main agent's context small and fast. Several sub-agents
started in the same turn run in parallel:

```
╭ 3 sub-agent, 3 chạy cùng lúc · context mỗi cái ~9.6k
  [1] find admin routes          ⚙ read_file {"path":"src/routes.rs"} · 12s
  [2] summarize cargo build errors ✓ 41s
  [3] find password hashing       💭 đang nghĩ · 20s
╰ sub-agent xong · 58s
```

- Sub-agents **only read** (read files, list, run commands) — they never edit files, so
  they can never overwrite each other. Their shell commands still ask you, tagged
  `[sub-agent 2]`.
- How many run at once follows the context size: 8k → one at a time; 16k → 1–2; 32k → 3.
- To have the agent use them, just say so: *"use sub-agents to search … in parallel"*.
- Config `"parallel_agents": 1` = always one at a time; `0` = off.
