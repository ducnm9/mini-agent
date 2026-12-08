# Customizing: rules, skills, MCP

## Per-project rules

Put one of these files at the root of your project — the agent reads it at startup (you
will see `[rules: AGENTS.md]`):

1. `AGENTS.md`
2. `.mini-agent/rules.md`
3. `CLAUDE.md`

Write what the agent should always remember: how to build / test, code conventions,
directories it must not touch…

```markdown
# Project conventions
- Build: `cargo build`; test: `cargo test`. Run the tests before saying you're done.
- Never edit migrations in `migrations/` that have already run.
- User-facing error messages are in English.
```

## Skills

A skill is a `.md` file explaining how to do one kind of task. Put it in
`.mini-agent/skills/` (per project) or `~/.config/mini-agent/skills/` (shared):

```markdown
---
name: release
description: Steps to publish a new version
---
1. Bump the version in Cargo.toml
2. Update CHANGELOG.md
3. ...
```

The agent only loads the name and description; it reads the full skill when a task
matches.

## MCP

Add tools from MCP servers (stdio or HTTP) in the config:

```json
{
  "mcp": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/allowed/path"]
    },
    "remote": {
      "url": "http://127.0.0.1:3333/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

The tools appear as `<server>__<tool>` (e.g. `filesystem__read_file`) and always ask before
running (unless `--yolo`). Requires the `openai` provider.
