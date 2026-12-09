# First-time setup

Create `~/.config/mini-agent/config.json`:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "reasoning_effort": "low",
  "auto_approve": ["write_file", "edit_file"]
}
```

That is all you need. Every other key has a sensible default:

| Key | Default | Meaning |
|---|---|---|
| `provider` | `openai` | which provider to start with: `openai` (recommended), `simple` (LM Studio's `/api/v1/chat`), `unsloth`, or a name from `providers` |
| `providers` | — | your servers, each with its own `base_url`, `model`, `api_key`, `context_tokens` — see [Providers](providers.md) |
| `base_url` | Ollama `http://localhost:11434/v1` | server address; LM Studio is `http://localhost:1234/v1` |
| `model` | — | model name exactly as the server calls it |
| `reasoning_effort` | (model decides) | thinking level: `none`, `low`, `medium`, `high` — see [section 10](thinking.md) |
| `show_thinking` | `true` | show what the model is thinking (dimmed) |
| `context_tokens` | asked from LM Studio, else 8192 | context budget; set it by hand for Ollama etc. |
| `auto_approve` | `[]` | tools that run without asking — see [section 7](tools-approvals.md) |
| `yolo` | `false` | approve **every** tool (careful) |
| `max_steps` | `30` | steps per turn before asking whether to continue |
| `parallel_agents` | `3` | most sub-agents running at once; `0` turns sub-agents off |
| `mcp` | — | extra tools from MCP servers — see [section 14](customizing.md#mcp) |

**Precedence:** command-line flag > environment variable > config file > default.

| Flag | Environment variable | Same as |
|---|---|---|
| `--provider` | `LLM_PROVIDER` | `provider` |
| `--base-url` | `LLM_BASE_URL` | `base_url` |
| `--model` | `LLM_MODEL` | `model` |
| `--context` | `LLM_CONTEXT` | `context_tokens` |
| `--think` | `LLM_THINK` | `reasoning_effort` |
| `--yolo` | — | `yolo` |
| — | `MINI_AGENT_CONFIG` | path to a different config file |
