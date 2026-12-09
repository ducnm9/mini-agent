# Providers: LM Studio, Unsloth and your own

Put every server under `"providers"`; `"provider"` picks the one used at startup.
Settings shared by all of them (`reasoning_effort`, `auto_approve`…) stay at the top.

```json
{
  "provider": "lmstudio",
  "reasoning_effort": "low",
  "auto_approve": ["write_file", "edit_file"],
  "providers": {
    "lmstudio": { "base_url": "http://localhost:1234/v1", "model": "qwen/qwen4-35b-a3b" },
    "unsloth":  { "api_key": "sk-unsloth-YOUR_KEY", "base_url": "http://127.0.0.1:8888/v1", "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S" },
    "splash":   { "base_url": "http://127.0.0.1:8000/v1", "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M", "context_tokens": 65536 }
  }
}
```

Each entry can hold `base_url`, `model`, `api_key`, `context_tokens` (and, at startup,
`reasoning_effort`). Nothing leaks between entries: the key of one is sent only to that one.

Names are yours to choose. All use the OpenAI protocol, except the built-in
`simple` (LM Studio's `/api/v1/chat`). `unsloth` is a preset: without an entry it defaults to
`http://127.0.0.1:8888/v1` and needs an API key.

> The older layout (`base_url`/`model` at the top level plus an `"unsloth": {...}` section) still works.

## Switching

```bash
mini-agent --provider splash
```

Or in the REPL: `/provider` and press Tab to list your providers, then `/provider unsloth`.
Each switch changes base URL, model and key together and re-reads the context size:
`[provider = unsloth · base = … · model = … · ctx 200k]`.

## Context size

The agent asks the server: LM Studio's model info, then `/v1/models` (`context_length`), then
`/props`; otherwise 8192. `context_tokens` (or `--context`) always wins.

> A 200k or 1M window means trimming starts only near 70% of it. On a quantised model, long
> sessions can get slow long before that. Set `"context_tokens": 32768` or `65536`.

## Troubleshooting

| Symptom | Cause |
|---|---|
| Context shows `8k` on Unsloth | no API key, so `/v1/models` returned 401; add `api_key` |
| `401` errors | wrong or missing key in that provider's entry |
| `/provider` Tab does not list a name | restart the REPL after editing the config |

More: [field review of mini-agent + Unsloth](https://github.com/ducnm9/mini-agent/blob/main/docs/REVIEW-unsloth.md).
