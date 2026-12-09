# Providers: LM Studio and Unsloth

mini-agent has three provider presets:

| Provider | Protocol | Default address | Needs key |
|---|---|---|---|
| `openai` | OpenAI-compatible `/v1/chat/completions` | your `base_url` (LM Studio: `http://localhost:1234/v1`) | no |
| `simple` | LM Studio `/api/v1/chat` | your `base_url` | no |
| `unsloth` | OpenAI-compatible, Bearer key | `http://127.0.0.1:8888/v1` | **yes** |

## Keeping LM Studio and Unsloth side by side

Leave your LM Studio settings at the top level and add a section named after
the provider:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "unsloth": {
    "api_key": "sk-unsloth-YOUR_KEY",
    "base_url": "http://127.0.0.1:8888/v1",
    "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S"
  }
}
```

Rules:

- Top-level `base_url`, `model`, `api_key` and `context_tokens` apply **only to
  the provider named in `"provider"`**. They are never carried over to another one.
- A section named after a provider overrides them when that provider is used.
- The key is sent only to the provider it belongs to.
- `reasoning_effort` in a section applies at startup (`--provider unsloth`), not
  when you switch with `/provider`.

## Custom providers (any OpenAI-compatible server)

Any other name is a custom provider (OpenAI protocol). Define it under
`"providers"` in the default config, then use `--provider <name>` or
`/provider <name>`:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "providers": {
    "splash": {
      "base_url": "http://127.0.0.1:8000/v1",
      "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M",
      "context_tokens": 65536,
      "api_key": "optional"
    }
  }
}
```

Same rules as `unsloth`: each provider has its own base URL, model, key and
context, and none leaks into another. Tip: when a server reports a huge
context (e.g. 1M), set `context_tokens` yourself.

## Switching

Start on Unsloth:

```bash
mini-agent --provider unsloth
```

Or switch inside the REPL with `/provider unsloth` and `/provider openai`.
Each switch changes base URL, model and key together, then re-reads the
context size. You will see a line like
`[provider = unsloth · base = … · model = … · ctx 200k]`.

## Context size

The agent asks the server how large the context is: LM Studio's model info,
then `/v1/models` (`context_length`), then `/props`. If it finds nothing it uses 8192.
Setting `context_tokens` (or `--context`) always wins.

> A 200k window means trimming starts only near 140k tokens. On a quantised
> model, long sessions can get slow well before that. If so, set
> `"context_tokens": 32768`.

## Troubleshooting

| Symptom | Cause |
|---|---|
| Context shows `8k` on Unsloth | no API key, so `/v1/models` returned 401; add `api_key` |
| `401` errors | wrong or missing key for the `unsloth` section |
| Unsloth uses your LM Studio model name | you put the Unsloth values at the top level; move them into the `"unsloth"` section |

More: [field review of mini-agent + Unsloth](https://github.com/ducnm9/mini-agent/blob/main/docs/REVIEW-unsloth.md).
