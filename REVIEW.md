# mini-agent review (vs opencode, lessons from Claude Code)

Date: 2026-12-08 · Perspective: senior AI engineer

## 0. Summary (this section is enough)

- **mini-agent does what it was built for**: it runs well on local LLMs. On the same model and the same tasks it is **1.5–3× faster than opencode** and uses **about 7× fewer fixed tokens per request**. Both produce correct results (pytest green).
- That advantage comes almost entirely from **one design decision**: keep the prompt and tool schemas small (1.4k tokens vs 9.7k) and manage context actively.
- Real weaknesses found: no **dedicated search tools** (`grep`/`glob`), `read_file` **has no line numbers** (consequence seen: `file:line` citations were off), **no environment block** (the model spent 3 steps probing for `python`), `edit_file` only matches exactly, no sampling params, no session save/resume, no undo.
- Direction: **don't chase opencode's/Claude Code's feature breadth**. Learn what *reduces steps and tokens*: plan mode, todo, verify hooks, grep/glob, deferred tools. Concrete proposals in sections 4–5.

> ⚠️ Limits of the measurements: each configuration was run **once** (n=1), on one model (`qwen/qwen4-35b-a3b` Q4_K_M, LM Studio, 32k context, M1 Max 64GB), on small Python tasks. Enough to see the trend and large gaps, **not enough for statistical conclusions**. The Claude Code section is based on knowledge of the product and was **not measured**.

---

## 1. How it was measured

Fixture: a small Python package (`shop/`: `pricing.py`, `cart.py`, `report.py` + `test_cart.py`) with one bug (`pct / 10` instead of `/ 100`).

- mini-agent: `target/release/mini-agent --yolo "<task>"` with the user's `~/.config/mini-agent/config.json` (`reasoning_effort: low`).
- opencode v2.4.1: `opencode run -m lms/qwen/qwen4-35b-a3b` with an **isolated config** (separate `XDG_CONFIG_HOME`). The first run with the user's global config was disturbed by the *oh-my-opencode (orchestrator)* plugin (396s) and was **discarded**.
- A Python proxy logged every request to measure prompt size and the `usage` returned by LM Studio.

## 2. Measurements

### 2.1 Time and correctness

| Task | mini-agent | opencode | Result |
|---|---|---|---|
| T1: run tests, find and fix the bug | **29 s**, 3/3 pass | 62 s, 3/3 pass | both correct |
| T2: add `Cart.remove`, a `Subtotal` line, 3 new tests, fix the remaining bug | **40 s** (13 tool calls), 6/6 pass | 128 s, 6/6 pass | both correct; opencode wrote more tests (+26 lines vs +19) |
| T3 (mini-agent only): find the compaction logic in the 3.5k-line `main.rs`, `--context 8192` | 30 s | — | correct logic and 70/60/90% thresholds, **line numbers off by ~7** |

### 2.2 Prompt overhead (measured from `usage.prompt_tokens`)

| | mini-agent | opencode |
|---|---|---|
| First request | **1,427 tokens** | **9,730 tokens** |
| System prompt | 1.6k chars | 20.5k chars |
| Tool schemas | 7 tools, 3.8k chars | 14 tools, 18.4k chars |
| After ~7 steps (task T1) | 2,335 tokens | 12,220 tokens |
| Extra requests | none | 1 request to generate the session title (489 tokens) |
| `reasoning_effort` | sends `low` | not sent |

**Meaning**: at 8k–16k context (a sensible size for a fast model), opencode **spends 60–100% of the budget on the fixed part alone**; mini-agent spends ~10–17%. Every step also has to prefill whatever is not cached, so most of the time gap in table 2.1 comes from here (plus opencode tends to think more because effort is unbounded: one step used ~400 reasoning tokens).

## 3. Assessment of mini-agent

### Strengths (keep)
1. **Minimal prompt/tools**: measured, see 2.2.
2. **Three-layer context management**: truncating tool results, eliding history in batches (keeping the cache prefix), progress notes when still full, plus token calibration against the real `prompt_tokens`. Far better than the defaults of "cloud-minded" agents.
3. **Sub-agents sized by free context**, and detection that the server shares KV across concurrent requests. Rare in other agents.
4. **Handling of truncated tool calls** (`finish_reason: length`, replaced by `{}` to avoid LM Studio's HTTP 500). Exactly the kind of failure that only shows up locally.
5. Controllable `reasoning_effort`; background jobs, timeouts and Esc Esc are solid; a single Rust binary with instant startup.

### Weaknesses (with evidence)

| # | Issue | Evidence | Severity |
|---|---|---|---|
| 1 | **No environment block** (OS, cwd, whether python/node exist, git) | T1: the model ran `python`, `python3`, then probed `python3.11` for 3–4 steps before reading code (~10 s wasted) | High |
| 2 | **`read_file` has no line numbers** | T3: cited `file:line` was off by ~7 (actual `2271`, model said `2264`). `read_file_part` (src/main.rs:2029) returned plain text | High |
| 3 | **No dedicated `grep`/`glob`**; the model writes `grep`/`sed -n` through `run_bash` | T3: all exploration went through `run_bash`; without `--yolo` every call prompts `[y/N]` | High |
| 4 | `edit_file` matches **exactly only** | local models often get whitespace/newlines wrong; the error only says "not found", with no hint of the closest text | Medium |
| 5 | No sampling params (`temperature`, `top_p`, `min_p`…) | `grep temperature src/main.rs` = 0 | Medium |
| 6 | No session save/resume, no undo/checkpoint | the README itself lists them as missing | Medium |
| 7 | No loop guard (same tool call repeated) and no retry/backoff on server errors | `grep retry` = 0 | Medium |
| 8 | No todo/plan | the model drifts on multi-step work, especially after each compaction | Medium |
| 9 | `run_bash` is not sandboxed and has no per-command allowlist | the README says so; only y/N or `--yolo` (all-or-nothing) | Medium (safety) |
| 10 | Everything in one 3.5k-line file | hard to maintain as features are added | Low, but it will hurt |

## 4. Comparison with opencode

| Aspect | mini-agent | opencode | Winner with local LLMs |
|---|---|---|---|
| Prompt overhead | 1.4k | 9.7k | **mini-agent** (clearly) |
| Speed per step | fast | 1.5–3× slower (measured) | **mini-agent** |
| Small-context management | active, 3 layers | leans on "compact on overflow" | **mini-agent** |
| Reasoning control | yes | not sent by default | **mini-agent** |
| Search tools (grep/glob/patch) | missing | complete | opencode |
| LSP/diagnostics after edits | no | yes | opencode |
| Sessions, resume, undo/snapshot | no | yes | opencode |
| Plan/build modes, custom agents | no | yes | opencode |
| Many providers, plugins, TUI | few | many | opencode |
| Fine-grained permission patterns | y/N/always | yes | opencode |
| Install/startup | single Rust binary | Node/Bun, heavier | **mini-agent** |

**Conclusion**: opencode wins on *breadth* (integrations, conveniences); mini-agent wins on *efficiency under constrained resources*. That is the place to stand; don't try to chase every opencode feature.

## 5. What to learn from Claude Code (selected for local LLMs)

Keep only what **reduces steps or tokens**; skip what only helps large models.

1. **Plan mode (read-only → approve → then edit)**: small models rush into editing. The plan phase gets only read tools and can raise `reasoning_effort` to `high`; the execution phase uses `low`/`none`.
2. **Todo/checklist, restated at the tail of the context**: the cheapest "attention anchor" for a small model, and it survives compaction (put it into the progress notes).
3. **Dedicated search tools** (`grep`, `glob`), **auto-approved, output-capped, with line numbers**: fewer tokens for the model to generate for shell commands, and no more y/N prompts for read-only operations.
4. **Read-before-edit** (refuse to edit an unread file) plus an `edit_file` error that returns the *closest text*: cuts the trial-and-error loop of small models.
5. **Hooks** (run tests/lint after edits, configured in the config): verification becomes **deterministic** instead of depending on the model remembering to run it; return only the compressed failure tail.
6. **Pattern-based permissions** (`run_bash(git diff*)`, `run_bash(pytest*)` auto-approved) instead of all-or-nothing.
7. **System reminders appended at the end** rather than editing the prompt head: keeps the prefix stable so the KV cache still works (mini-agent already understands this principle in its history eliding).
8. **Load tools on demand (deferred tools)**: with many MCP servers, don't put every schema in each request; expose names and load schemas when needed. This is how to keep the "1.4k tokens" advantage as it grows.
9. **Session resume + rewind/checkpoint** (can be built on `git stash`/temporary commits in the working directory).

Not worth learning: IDE/UI integration, complex multi-agent setups, long behavior-describing prompts. They eat context that a local model cannot make use of.

## 6. An optimal flow to squeeze the limits of a local LLM

The real limits and how to answer them:

| Limit | Symptom | Proposed flow |
|---|---|---|
| **Context window** | forgets the task, compacts a lot | Budget-based profiles: ≤8k = minimal tools, no sub-agents; 16–32k = full; ≥64k = relax the eliding thresholds. Todo + structured progress notes |
| **Slow prefill** (reading a long prompt) | seconds per step | Keep the **prefix immutable** (system, tools, static environment block); append everything dynamic at the **tail**; never edit old messages outside an eliding batch. Show `prefill ms` / `tok/s` for tuning |
| **Slow decode + expensive thinking tokens** | `high` thinks for a very long time | **Adaptive thinking**: default `low`; escalate to `high` for exactly one step after 2 consecutive failing tool/test results; `none` for mechanical edits (rename, add a line) |
| **KV sharing under parallelism** (measured: 1 request ~44 tok/s, 4 requests ~88 tok/s total) | parallel still wins on total throughput | Use idle slots for **parallel read-only exploration** in the plan phase; keep the context-based limit as today |
| **Unreliable tool calls** | broken JSON, wrong arguments | (a) fuzzy `edit_file` + hints; (b) **loop guard**: same tool+arguments 3 times → insert a nudge/change of strategy; (c) if the backend supports it (llama.cpp), use **grammar/JSON-schema constraints**; (d) auto-repair common JSON syntax errors |
| **Small model, weak judgment** | minor logic mistakes | Mandatory verify hook after edits; compressed test results (errors + `file:line`) returned directly, **not through a sub-agent** (sub-agents cost extra prefill) |
| **Limited RAM** | only one large model | Route to a `small_model` (e.g. the `qwen2.5-coder:3b` already installed) for **progress notes, summaries, titles**; the large model only for main reasoning. 37 GB + 2 GB still fits in 64 GB |
| **Re-exploring every session** | wasted read/search steps | An on-disk **repo map** (ctags/tree-sitter, ~500 tokens: file → key symbols), loaded at session start instead of many `list_dir`/`grep` steps |
| **Sampling** | repetition, drift | Configure `temperature`/`top_p`/`min_p`/`repeat_penalty` per model (per-model config with safe defaults: low temperature ~0.2–0.6 per the model card) |

### Proposed loop

```
[start]         detect context + profile → load static env block + repo map + rules/skills (catalog)
[plan]          effort=high · read-only tools · grep/glob auto-approved · (parallel if KV allows) → todo
[act]           effort=low/none · edit (fuzzy match) → automatic verify hook (compressed) → on failure: escalate effort one step
[keep context]  evict in batches → structured notes (todo + findings + next step) via small_model
[finish]        short report + checkpoint (git) + save session for --resume
```

## 7. Prioritized roadmap

**P0 (1–2 days, highest value, low risk)**: fix exactly the failures that were measured
1. Static environment block in the system prompt (OS, cwd, whether `python3`/`node`/`cargo` exist, whether inside a git repo).
2. `read_file` returns **line numbers** (like `   42│ ...`); dedicated `grep`/`glob`, auto-approved, output-capped, with line numbers.
3. `edit_file`: on a mismatch return the closest text; try matching ignoring whitespace differences.
4. Sampling params in config + tool-call loop guard + retry/backoff on 5xx errors.
5. Per-turn statistics: `prompt_tokens`, prefill time, decode tok/s (so every later optimization is **measurable**).

**P1 (a few days)**
6. Plan mode + todo (carried in the progress notes).
7. Verify hook after edits; pattern-based permissions.
8. `--resume` (save the conversation as JSON) + checkpoints via git.
9. `small_model` for summaries/notes.
10. Split `main.rs` into modules (no behavior change) before adding 6–9.

**P2 (when needed)**
11. Repo map; adaptive thinking; grammar-constrained tool args; deferred tool schemas for MCP.

## 8. Next steps for firmer conclusions

- A benchmark of ~10 tasks (bug fix, feature, refactor, understanding a large repo, tasks needing >1 compaction), each configuration run ≥3 times, recording time, steps, tokens, pass/fail. Right now there are only 3 measurements.
- Compare 1–2 more models (e.g. `qwen2.5-coder:3b` on Ollama: a 3B model will expose tool-call weaknesses that the 35B-A3B hides).
- Measure the *individual* effect of each P0 item with A/B runs (e.g. with/without the environment block: expected to save 3 steps in T1).

---

## 9. P0 upgrade results: before/after

Implemented: environment block, numbered `read_file`, `grep`/`glob` tools (auto-approved, also available to sub-agents), fuzzy `edit_file` with a closest-lines hint, sampling in config, tool-call loop guard, retry on transient errors, statistics (`"stats": true`). 6 new unit tests, all passing.

**Method**: same model `qwen4-35b-a3b`, each before/after pair run interleaved, token counts taken from LM Studio's `usage` through the proxy. "Score" = an objective check (pytest green + the right change; for T5, citing the right line number ±1). n=6 for T1/T2, n=3 for T3–T5.

| Task | Median time (before → after) | Requests | Prompt tokens | Score |
|---|---|---|---|---|
| T1 fix bug | 14.9 s → 16.9 s | 6.7 → 5.8 | 12.4k → 14.1k | 1.0 → 1.0 |
| T2 add feature + tests | 32.3 s → 35.4 s | 8.7 → 7.3 | 20.0k → 21.2k | 1.0 → 1.0 |
| T3 find 3 line numbers | 3.8 s → 4.3 s | 2.0 → 3.0 | 3.1k → 6.3k | 1.0 → 1.0 |
| **T4 rename a function across 7 files** | **24.3 s → 10.0 s** | **7.0 → 4.0** | **16.8k → 8.9k** | 1.0 → 1.0 |
| T5 read code, cite lines | 21.7 s → 23.3 s | 4.7 → 5.0 | 10.7k → 14.2k | 1.0 → 1.0 |

Fixed overhead (first request): **1,416 → 1,798 tokens (+382)**, from the environment block, the 2 new tools and the extra guidance in the prompt.

### Reading the results honestly

- **Clear win on multi-file work (T4)**: 2.4× faster, less than half the tokens. `grep` replaces a multi-step chain of `run_bash`/`sed`/`cat`.
- **The environment block works**: the request count in T1 and T2 dropped by ~1 (no more probing for `python`), but it **did not compensate** for the +382 fixed tokens, so the time for T1/T2/T5 **did not improve and was even ~5–15% slower** (within noise: T2 varied between 31 and 67 s in some runs).
- **T3/T5 line citations**: the old build was also 100% correct in this measurement. The ~7-line miss in section 3 is an *occasional* phenomenon that did not reproduce with n=3. Line numbers in `read_file` are insurance against it, **not proven by the data** on the 35B model.
- **Small model**: tried `qwen2.5-coder:3b` (Ollama): **score 0 for both builds** on every task, so nothing could be measured. 3B is below the usable threshold for this coding agent. A ≥7B model is needed to test the hypothesis that "the improvements help weaker models more".
- **Not measured separately**: retry, loop guard, sampling (no scenario in the test set triggered them). They are implemented but their effect is unproven.
- Additional finding: with Ollama and a non-thinking model, the `reasoning_effort` setting makes the request fail with 400 (`does not support thinking`); `--think default` must be used. Suggested fix: retry without `reasoning_effort` when this error appears.

### Next steps (drawn from the data)

1. Trim the new 382 tokens (tool descriptions and prompt) so T1/T2 are not slowed; consider loading `glob` only when needed.
2. Automatically drop `reasoning_effort` when the backend says "does not support thinking".
3. Extend the benchmark: more multi-file tasks (where `grep` wins), 7–14B models, n≥5.

---

## 10. Reducing overhead: results

Rewrote the system prompt, the 9 tool descriptions (dropping obvious parameter descriptions) and the environment block (`Env: cwd=…; macos; git repo; PATH has: …; missing: …`) more tersely. The guidance behavior is unchanged.

| | Original | After P0 | After trimming |
|---|---|---|---|
| Number of tools | 7 | 9 | 9 |
| System prompt | 1.6k chars | 2.0k | **1.1k** |
| Tool schemas | 3.8k chars | 4.7k | **3.4k** |
| First-request prompt tokens | 1,416 | 1,798 | **1,331** |

Re-run benchmark (qwen4-35b-a3b, before/after interleaved, n=4 per cell, medians):

![Before vs after benchmark chart](docs/benchmarks/before-after.svg)

| Task | Time before → after | Requests | Prompt tokens | Correct |
|---|---|---|---|---|
| T1 fix bug | 15.7 → 17.1 s | 6.2 → 6.5 | 11.7k → 12.5k | 100% → 100% |
| T2 add feature + tests | 41.8 → 36.3 s | 8.8 → 7.0 | 20.4k → 16.0k | 100% → 100% |
| T4 rename a function across 7 files | 21.6 → 9.8 s | 7.0 → 3.8 | 16.2k → 6.6k | 100% → 100% |
| T5 read code, cite lines | 29.5 → 25.3 s | 5.2 → 4.5 | 12.1k → 9.9k | **88% → 100%** |
| **Total** | **439 s → 356 s (−19%)** | | **242k → 180k (−26%)** | 97% → 100% |

Reading the results: the new build is now faster or on par on every task except T1, which is still ~1 s slower (within noise, n=4). In T5 the old build had 1 of 4 runs cite a wrong line while the new build was 4/4 correct, consistent with the line-number hypothesis for `read_file`, but with a small n it is only a hint, not proof.
