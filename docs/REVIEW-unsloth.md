# mini-agent + Unsloth: field review

A short review of running **mini-agent** (a small Rust coding agent) against a
local **Unsloth** server serving `unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S`.

> Scope and honesty note: the numbers below come from the server's own API
> panel during a real working session, plus the earlier controlled benchmarks
> in [REVIEW.md](../REVIEW.md). The panel is a single snapshot, not a
> benchmark. I did not run a controlled Unsloth-vs-LM-Studio comparison, so
> there is no claim here that one server is faster than the other.

## 1. The setup

| Piece | Value |
|---|---|
| Agent | mini-agent, `--provider unsloth` (OpenAI protocol, Bearer key) |
| Server | Unsloth API, `http://127.0.0.1:8888/v1` |
| Model | `Qwen4-35B-A3B` (MoE, ~3B active), GGUF `UD-IQ3_S` quant |
| Context | 262.1k window shown in the panel; `/v1/models` reports 204,800 |
| Hardware | local machine, single model loaded, no multi-model |

![Unsloth API panel during a mini-agent session](benchmarks/unsloth-api-panel.webp)

## 2. What the panel shows

Snapshot taken while the agent was mid-task:

| Metric | Value | Reading |
|---|---|---|
| Generation speed | 50.0 tok/s | Good for a 35B-class model on local hardware, thanks to the MoE design |
| Requests (recent log) | 50 | One agent turn = one request, so this is ~50 tool-loop steps |
| Avg latency | 10 s (max 84 s) | The 84 s outlier is most likely one long generation or a cold prefill; not investigated |
| In flight | 1 | The agent is strictly sequential; nothing queues |
| Errors | 2 (4% of finished) | Cause unknown from the panel. Candidates: my earlier tests without the API key (401), or aborted requests. Not verified |
| Tokens | 1,560,496 in / 15,682 out | **~100 : 1 input to output** |
| Live context | 38.6k / 262.1k | About 15% of the window used |

### The number that matters: 100 : 1

An agent loop re-sends the whole conversation on every step, so input tokens
dwarf output tokens. 1.56M input tokens against 15.7k output means the session
is **prefill-bound, not decode-bound**. Decode speed (50 tok/s) is what looks
impressive on the panel, but what the user waits on is how fast the server can
digest a long prompt it has mostly seen before.

That is why the P0 work in this repo targeted the prompt rather than the
sampler:

- A stable, short system prompt and tool list (first request 1,416 → 1,331
  tokens) so the server's prefix/KV cache keeps hitting.
- No volatile content (timestamps, shuffled tool order) near the top of the
  prompt.
- Context trimming only when needed, so the cached prefix is not invalidated
  every turn.

Whether Unsloth reuses the prefix cache between requests is something I have
**not measured here**; the panel does not expose cache hits. It is the first
thing to check if latency drifts up as the session grows.

## 3. Why the combination works

1. **Small agent prompt leaves room for the model.** mini-agent's first request
   is ~1.3k tokens versus ~9.7k for opencode in the earlier comparison. With a
   quantised 35B model, every saved prompt token is prefill time you do not
   pay on each of those 50 steps.
2. **MoE model suits tool loops.** Only ~3B parameters are active per token, so
   the many short tool-call generations (a `grep`, an `edit_file`) come back
   quickly. Long monolithic answers are the minority in an agent session.
3. **OpenAI-compatible endpoint means no glue.** Unsloth speaks the same
   streaming + tool-call protocol, so the provider is a preset: base URL, model
   id and Bearer key. Nothing model-specific in the agent.
4. **Server-reported context is picked up automatically.** The agent reads
   `context_length` from `/v1/models`, so the trim thresholds follow the loaded
   model instead of a hard-coded 8k.

## 4. Friction found (and fixed in this PR)

These came from actually using the pairing, not from reading docs:

| Problem | Cause | Fix |
|---|---|---|
| `/provider unsloth` only changed the label | Switching did not touch base URL, model or key | `switch_provider` now swaps all three together and refreshes the context budget |
| Context showed 8k on Unsloth | `/v1/models` returned 401 without the key, so detection silently fell back to the default | Key is sent on detection; a warning is printed when the unsloth preset has no key |
| LM Studio config leaked into Unsloth | Top-level `base_url`/`model` always applied | Top-level endpoint keys now apply only to the provider named in `"provider"`; an `"unsloth": {...}` section overrides per provider |
| Key sent to the wrong server | Single global key | Key is bound to its provider and only sent there |

## 5. Caveats and things to watch

- **Context budget is large.** With ~200k detected, trimming only starts around
  140k (70%). On a quantised model that can be slow and less accurate long
  before then. If a session degrades, set `"context_tokens": 32768` in config;
  an explicit value always wins over detection.
- **262.1k vs 204.8k.** The panel and `/v1/models` disagree on the window. The
  agent trusts the API value, which is the more conservative of the two.
- **Quantisation.** `UD-IQ3_S` is an aggressive quant. It handled `grep`/`edit`
  tool calls correctly in my checks, but I have not scored it on the T1-T5
  benchmark suite, so no correctness claim is made for it.
- **Single sample.** One panel snapshot says nothing about variance, cold-start
  cost or behaviour under longer sessions.
- **Not tested:** the REPL `/model` picker against a live Unsloth server, and
  `reasoning_effort` set inside the `unsloth` config section when switching with
  `/provider` (it applies at startup only).

## 6. Suggested next measurements

1. Run the T1-T5 benchmark against both servers with the same GGUF quant,
   interleaved, n ≥ 4, same as the earlier method.
2. Log prompt-cache hit rate per request (the proxy already records `usage`) to
   confirm the prefix stays warm across steps.
3. Record the cause of the 2 errors by capturing status codes in the proxy.

## 7. Config

Keep an existing LM Studio setup untouched and add a section:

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

Then `mini-agent --provider unsloth`, or `/provider unsloth` inside the REPL.

## Verdict

For a fully local, offline coding agent this is a credible pairing: ~50 tok/s
decode, a ~1.3k-token agent prompt, and a protocol that needs no adapters. The
real constraint is prefill on a growing context, so keep the prompt stable and
the budget modest. The unmeasured parts (cache hit rate, quant accuracy,
error cause) are listed above rather than assumed.
