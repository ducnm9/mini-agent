# mini-agent

**English** · [Tiếng Việt](README.vi.md)

> 📖 **User guide:** https://ducnm9.github.io/mini-agent/
> ([English](docs/en/src/README.md) · [Tiếng Việt](docs/vi/src/README.md))
>
> This README holds the technical notes (how it works inside). To build the docs locally:
> `./docs/build.sh`, then open `docs/site/index.html` (needs `cargo install mdbook`); the site
> updates automatically when you push to `main` (`.github/workflows/docs.yml`).
> Performance review and benchmarks: [REVIEW.md](REVIEW.md). Field review with Unsloth: [docs/REVIEW-unsloth.md](docs/REVIEW-unsloth.md).

```bash
cargo install --git https://github.com/ducnm9/mini-agent
```

A minimal coding-agent CLI (~1 Rust file) that talks to a **local LLM**. It reads/edits files
and runs shell commands in the current directory, with realtime streaming and a tool-calling loop.

Providers: the **OpenAI** protocol (Ollama, llama.cpp, **LM Studio**, vLLM, Unsloth, or any
OpenAI-compatible server you name under `"providers"`) and LM Studio's **"responses"** endpoint
`/api/v1/chat`. Switch at runtime with `/provider` (Tab lists them). See [Provider](#provider).

## Requirements

- Rust (cargo)
- A running LLM backend. The quickest is Ollama:
  ```bash
  ollama pull qwen2.5-coder:7b
  ollama serve   # default http://localhost:11434
  ```
  > Use a model **with tool/function-calling support** (Qwen 2.5/3 Coder works well).
  > Small models often call tools incorrectly.

## Build

```bash
cargo build --release
# binary: ./target/release/mini-agent
```

## Global install (use it like opencode)

```bash
cargo install --path .
```

The binary lands in `~/.cargo/bin/mini-agent`, so you can run `mini-agent` from any directory.
Make sure `~/.cargo/bin` is on your `PATH`.

## Sending images (vision)

Needs a **vision model** (e.g. qwen-VL, or qwen4 in LM Studio) and the `openai` provider.

```bash
# one-shot: the --image flag can be repeated
mini-agent --image shot.png "What is in this screenshot?"
mini-agent --image a.png --image b.png "Compare these two images"

# in the REPL: drag an image into the terminal, then type your question (see "Drag and drop" below)
› /Users/me/Desktop/Screenshot\ 2026-12-08\ at\ 10.15.32 AM.png what is this error?
# or:
› /img ./diagram.png explain this diagram
```

Images are read → base64 → attached as `image_url` (the OpenAI vision format).
The `simple` provider does not support images (it warns and skips them).

**Large images are downscaled before sending** (long side 1280px, using `sips`, which ships with
macOS; other systems send the original). Measured on qwen4/LM Studio: a 2880×1800 Retina
screenshot costs ~4k tokens (half of an 8k context); 1440×900 ~1.3k; downscaled ~1k.

## Config file

Skip typing flags every time. Create `~/.config/mini-agent/config.json`
(or point elsewhere with the env var `MINI_AGENT_CONFIG`):

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "yolo": false
}
```

Precedence: **CLI flag > environment variable > config file > default**.

### Step limit per turn (`max_steps`)

Each time the agent asks the model is one **step** (if the model batches several tool calls in
one reply, that is still one step). By default a turn runs at most **30 steps** (set
`"max_steps": 30` in the config to change it). When the limit is hit:

- **In the REPL**: it asks `? Ran 30 steps without finishing. Run 30 more steps? [Y/n]` —
  Enter continues; `n` (or Ctrl-D) stops and lets the model write a report; **Esc Esc** (or
  Ctrl-C) stops immediately with no report.
- **When stopping** (or running one-shot without a terminal to ask, or as a sub-agent): the agent
  sends one more request **with tools disabled** (`tool_choice: "none"`) so the model **writes a
  report**: what is done, what is not (which errors remain open), and what it would do next. Type
  `continue` and it resumes from there. A sub-agent that hits the limit returns this report to
  the main agent.

## Context: keeping the model fast with a short context

The fuller the context, the slower every step, so mini-agent keeps the **number of tokens actually
sent** small instead of needing a large window:

- **Knows its budget** — asks LM Studio how much context the loaded model has
  (`/api/v0/models/<model>`), re-checked before every turn, so changing the context in LM Studio is
  picked up immediately. For other backends (Ollama…) set it by hand: `"context_tokens": 16384` in
  the config, `--context 16384` or env `LLM_CONTEXT`. If it can't be detected the default is 8192.
- **The prompt shows usage** — `[2.1k/8k] ›`. The number comes from an estimate that is
  **calibrated against the real `prompt_tokens`** the server returns each turn (within ~5%).
- **Each tool result is capped** at ~1/6 of the budget. `read_file` on a large file returns it in
  parts with a footer `[lines 1-120 of 1700; call read_file with offset=121 to continue]`, and takes
  `offset`/`limit` to read exactly the part needed. Long `run_bash` output is cut in the middle
  (head + tail are kept, since errors are usually at the end). Files inserted via `@mention` are
  capped the same way.
- **History is trimmed in batches** — past 70% of the budget, the **oldest** tool results /
  attached files / images are replaced by a one-line summary until usage is back to 50%. The model
  knows to call the tool again if it needs them. This is done in batches, not every step, because
  LM Studio reuses its cache for the unchanged start of the history; editing the history constantly
  forces it to re-read from the beginning, which is even slower.
- **Progress notes when trimming isn't enough** — a long task piles up hundreds of small steps;
  after trimming each is still a few lines, so the context keeps filling (30.9k → 30.8k) and the
  model forgets what it already read and keeps re-reading. If usage is still above 60% after
  trimming, the agent asks the model to **write progress notes** (no tool calls): the task, what is
  done (which files), what was found with `file:line`, which errors remain open, the next step. The
  whole old history is replaced by *your request + those notes*, and the model continues from "next
  step" without redoing finished work. It shows
  `[context: 31k → 2.4k, old history replaced by progress notes]`.
  If this has to happen more than 3 times in one turn (the context is too small for the job) the
  model stops and writes a report suggesting a larger context or splitting the task.
- **`/compact`** — does the above immediately (the model writes progress notes in place of the
  history); if that fails, it trims old content. Unlike `/clear`, which wipes everything. The system
  prompt also tells the model to read in parts and to delegate multi-file exploration to
  `spawn_agent` so only a summary comes back.

**Tuning LM Studio for balance** (the settings shown when loading a model):

| Option | Set to | Why |
|---|---|---|
| Context Length | **16384** | enough for multi-step tasks given the mechanisms above |
| Flash Attention | **on** | faster attention at long context, less memory |
| K/V Cache Quantization | **Q8_0** | KV cache about half the size, nearly the same quality |
| GPU Offload | **max** | pushing layers to CPU just to raise context is where it gets really slow |

## Environment, line numbers, tolerant edits, sampling, stats

- **Environment block** — the system prompt carries cwd, OS, which tools are on `PATH`
  (`python3`, `node`, `cargo`…) and which are *missing*, so the model doesn't spend steps probing for
  `python`. Computed once per session (keeps the prefix cache valid).
- **`read_file` numbers its lines** (`  42| code`) so the model can cite `file:line` exactly. If the
  model copies the prefix into `edit_file`, it is stripped automatically.
- **`edit_file` tolerates mistakes**: if the exact text isn't found it tries matching ignoring
  indentation/trailing whitespace (only when exactly one place matches, and it re-indents the new
  text to the file's real indentation); if there is still no match it returns the closest lines with
  their numbers so the model can copy them exactly.
- **Loop guard** — on the 3rd identical tool call (same arguments) with no file changed in between,
  the result carries a note telling the model to change approach.
- **Retry** — transient errors (429/502/503/504, dropped connections) are retried up to 2 times.
- **Sampling** — `"sampling": {"temperature": 0.3, "top_p": 0.9}` in the config is merged into
  every chat request.
- **Stats** — `"stats": true` (or env `MINI_AGENT_STATS=1`) prints after each turn: number of
  requests, total prompt/completion tokens, time waiting for the first token (≈ prefill) and decode
  speed. The numbers accumulate over the whole process.

## Thinking (reasoning models)

Reasoning models (e.g. qwen4) "think" before answering. mini-agent controls how much through the
standard OpenAI parameter `reasoning_effort`; backends that don't understand it ignore it (with
LM Studio + qwen4, `chat_template_kwargs`/`/no_think` are ignored and only `reasoning_effort` works).

| Level | When to use |
|---|---|
| `none` | no thinking, fastest — **easy to get wrong** when reasoning is needed (tried: wrong time calculation) |
| `low` | **recommended for everyday use**: read/edit/run commands, fast and still correct |
| `medium` | close to the model's default |
| `high` | hard bugs, design — the model may think longer (it still decides how long) |
| `default` | send nothing, let the model choose |

Set it in the config, with `--think low` / env `LLM_THINK`, or change it mid-session with `/think low`:

```json
{
  "reasoning_effort": "low",
  "show_thinking": true
}
```

The thinking is **printed dim** after `💭` so you can tell the model is thinking and not hung. To
hide it: `"show_thinking": false` or `/think hide` — then only `💭 thinking…` shows and is erased
when the answer starts. The thinking is **not stored in the history**, so it doesn't fill the
context over time.

> Ollama rejects `reasoning_effort` for models without thinking support (HTTP 400, "does not
> support thinking"); use `--think default` there.

## Sub-agents (run in parallel)

The model calls the `spawn_agent` tool to hand a job to a **sub-agent with its own clean context**.
The sub-agent runs its own tool loop and returns only a **short result** (~200 words, with
`file:line`) to the main agent, so the main context stays small, fast and rarely needs trimming.

**Several `spawn_agent` calls in the same reply run in parallel**:

```
╭ 3 sub-agents, 3 running at once · context each ~9.6k
  [1] find admin route        ⚙ read_file {"path":"src/routes.rs"} · 12s
  [2] summarize cargo errors  ✓ 41s
  [3] find password hashing   💭 thinking · 20s
╰ sub-agents done · 58s
```

- **When the model delegates** (per the system prompt): reading/searching more than ~3 files; a
  command with long output where only the gist matters (build, test → ask a sub-agent for the
  errors with `file:line`); several independent questions → several `spawn_agent` calls in one reply.
- **Sub-agents are read-only**: they get `read_file`, `list_dir`, `grep`, `glob`, `run_bash` — no
  `write_file`/`edit_file`, no MCP. Editing is the main agent's job, so parallel sub-agents never
  overwrite each other. `run_bash` still asks for confirmation as usual; questions from different
  sub-agents are queued and labelled `[sub-agent 2]`.
- **Ctrl-C** stops all running sub-agents (and their commands) and returns to the prompt.
- Sub-agents cannot spawn sub-agents (one level). If one hits the step limit it returns a report
  instead of going silent. Only available with the `openai` provider.

### How many at once — computed from context

Measured on LM Studio (qwen4, 32k context): requests running at the same time **share the loaded
context** (2 × 11k worked, 4 × 18k failed with *Context size has been exceeded*), and running in
parallel gives **higher total throughput** (1 request ~44 tokens/s; 4 requests ~88 tokens/s in
total, ~22 each). So the agent computes: the context left beside the main conversation, divided
into slices of ~6k or more per sub-agent (up to 12k), at most `parallel_agents` of them:

| Loaded context | Typically |
|---|---|
| 8k | 1 at a time (sequential), each using the whole context |
| 16k | 1–2 |
| 32k | 3, each ~9k |

Config `"parallel_agents"`: the maximum number of sub-agents at once (default `3`); `1` = always
sequential; `0` = sub-agents off entirely (the model doesn't see the `spawn_agent` tool).

## MCP (Model Context Protocol)

Load extra tools from external MCP servers (over **stdio**). Declare them in the config:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "mcp": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/allow"]
    },
    "remote": {
      "url": "http://127.0.0.1:3333/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

Two transports:
- **stdio** — declare `command` + `args`: the agent spawns a subprocess and speaks JSON-RPC over
  stdin/stdout.
- **HTTP (Streamable HTTP)** — declare `url` (+ optional `headers`): it POSTs JSON-RPC, receives
  `application/json` or SSE, and manages `Mcp-Session-Id` itself.

On startup the agent handshakes with each server (`initialize` → `notifications/initialized` →
`tools/list`), then exposes the tools to the model as `<server>__<tool>` (e.g.
`filesystem__read_file`). A `[mcp: <name> — N tool(s)]` line shows when loaded. Every MCP tool call
**asks for confirmation** (unless `--yolo`); stdio servers exit when the agent does.

> Only the `openai` provider (native tools) can use MCP tools.

## Skills

Put skills (`.md` files) in `.mini-agent/skills/` (per project) or
`~/.config/mini-agent/skills/` (global). Each file has optional frontmatter:

```markdown
---
name: greet
description: How to greet a user in the house style
---
# Greet skill
When the user asks you to greet them, reply with EXACTLY: ...
```

On startup the agent loads only the **catalog** (name + description) into the prompt to keep it
small; when a task matches, it `read_file`s that skill for the full instructions: *progressive
disclosure*, like Claude Code. A `[skills: N]` line shows how many were loaded.

## Rules / agent files

On startup the agent reads these files from the current directory (if present) and puts them into
the system prompt, like opencode's `AGENTS.md` / Claude Code's `CLAUDE.md`:

1. `AGENTS.md`
2. `.mini-agent/rules.md`
3. `CLAUDE.md`

A `[rules: AGENTS.md]` line shows when one is loaded.

## Usage

One-shot mode:

```bash
mini-agent "read src/main.rs and summarize what it does"
```

Interactive mode (REPL):

```bash
mini-agent
› create hello.py that prints "hi" and run it
```

The REPL uses [reedline](https://crates.io/crates/reedline) (nushell's own line editor), so typing
feels like a shell:

- **Suggestion dropdown (Tab)** — type `/` at the start of a line then **Tab** to show the slash
  command menu (with a description for each); `/think ` + **Tab** lists the levels, `/model ` +
  **Tab** lists the models the server has; type `@` and part of a file name then **Tab** to show a
  menu of files in the cwd. ↑↓ to choose, Enter to accept.
- **Pick lists** — type `/model` or `/think` *with no argument* and press Enter to open a list: ↑↓
  to choose, Enter to confirm, Esc to cancel, type to filter. The model list comes from the server
  (LM Studio adds vision/text, loaded or not, context), skipping embedding models.
  ```
  Pick a model   ↑↓ choose · Enter · Esc cancel · type to filter
  › qwen/qwen4-35b-a3b  vision · loaded · ctx 8k (current)
    google/gemma-4-12b  text · not loaded · max 128k
  ```
  Choosing a model that isn't loaded makes LM Studio load it when the first message is sent, which
  will be slow once.
- **Drag and drop files** — drop a file onto the terminal window and the terminal pastes its path
  into the current line; keep typing your question and press Enter. Every **absolute** path (`/…`,
  `~/…`, `file://…`) to an existing file is attached: **images** (png/jpg/jpeg/gif/webp) are sent
  as images, other files are inlined like `@file`. It understands all 3 forms terminals paste:
  `My\ File.png` (Terminal.app, iTerm2, Ghostty), `'My File.png'` (VS Code), `file:///…`, including
  macOS screenshot names (with the narrow no-break space U+202F before AM/PM). The path stays in
  the question so the model knows the file name. Each attached file shows a `[📎 …]` line.
- **Multi-line paste** — pasting multi-line code/logs keeps the whole block in the input box
  (bracketed paste) instead of sending it line by line; Enter to send.
- **History** — **↑/↓** to browse old commands, **Ctrl-R** to search backwards. Stored in
  `~/.config/mini-agent/history.txt` (1000 lines), kept across sessions.
- **Shortcuts** — Ctrl-A/E to line start/end, Ctrl-W to delete a word, **Ctrl-D** to quit.
- **Esc Esc — stop the current work** (like opencode / Claude Code): while the agent runs, one Esc
  shows `[Esc again to stop]`, and a second Esc within 2 seconds stops immediately — the model
  thinking/streaming (even while the server is still reading a long prompt), a running shell command
  (the whole child process group), sub-agents, or a pending `[y/N]` question — then returns to the
  prompt to keep chatting; the conversation history is kept. Arrow keys don't count as Esc. Text
  typed while the agent runs is kept and is already in the prompt when it finishes/stops.
  - How: while a turn runs, the terminal switches to *cbreak* mode (per-key input, no echo; Ctrl-C
    is still SIGINT) and a thread reads keys; the y/N question reads keys itself and echoes them.
    When the turn ends the terminal is restored for reedline.
- **Ctrl-C** does the same as Esc Esc (once is enough); while typing it clears the line. Neither
  exits the program or stops background jobs (`/jobs stop`). (Don't use Ctrl-Z: it only *pauses*
  the agent, the process stays.)

In the REPL:

- **`@file`** — mention a file to insert its content into the question. Use an exact path
  (`@src/main.rs`) or just a name to search the cwd (`@main.rs`, **Tab** to pick from the
  dropdown); with several results it lists them so you can choose again.
  ```
  › @Cargo.toml what is the package name?
  › explain @src/main.rs and @README.md
  ```
- **Slash commands** (type `/` + **Tab** for the menu) — change settings mid-session without exiting:
  | Command | Does |
  |---|---|
  | `/model [name]` | change model (no name: open the pick list) |
  | `/provider [name]` | change provider (no argument: list them) |
  | `/base [url]` | change base URL |
  | `/yolo` | toggle skipping confirmations |
  | `/clear` | clear the conversation history (keeps the system prompt) |
  | `/compact` | the model writes progress notes in place of old history — frees context while keeping the thread of work |
  | `/think [none\|low\|medium\|high\|default\|show\|hide]` | thinking level / show-hide thinking (no argument: open the pick list) |
  | `/tools` | list the available tools |
  | `/img <path> <prompt>` | attach an image |
  | `/help` · `/quit` | help · quit |

Changing model / backend:

```bash
mini-agent --model qwen2.5-coder:7b --base-url http://localhost:11434/v1 "..."
# or via env:
export LLM_MODEL=qwen2.5-coder:7b
export LLM_BASE_URL=http://localhost:11434/v1
```

Skip confirmation for writing files / running commands (careful):

```bash
mini-agent --yolo "refactor utils.rs"
```

## Provider

There are 3 providers (`--provider`, default `openai`):

### `openai` — recommended

The OpenAI `/chat/completions` standard: `messages`, native `tools` and **streaming**. Use it for
Ollama, llama.cpp, vLLM and **LM Studio** (LM Studio fully supports this standard on port 1234):

```bash
# Ollama (default)
mini-agent "..."

# LM Studio — just point base-url at /v1
mini-agent --base-url http://localhost:1234/v1 --model qwen/qwen4-35b-a3b "..."
```

### `unsloth` — Unsloth server (OpenAI protocol + API key)

Same protocol as `openai`, with Unsloth's defaults (`http://127.0.0.1:8888/v1`, model
`unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S`) and a Bearer API key sent as
`Authorization: Bearer <key>` on every request. Set the key in one of three places (first wins):
`--api-key`, config `"api_key"`, or env `UNSLOTH_API_KEY` (also `LLM_API_KEY`). The key is never
printed.

Put every server under `"providers"` (any name works; all use the OpenAI protocol except `simple`) and
pick the startup one with `"provider"`. Each entry holds its own `base_url`, `model`, `api_key`,
`context_tokens`; switch with `--provider <name>` or `/provider <name>` (Tab lists them). The older layout
(top-level keys plus an `"unsloth": {...}` section) still works:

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

If the top-level `"provider"` is itself `"unsloth"`, the top-level keys apply directly (no section
needed). Top-level endpoint keys are never applied to a different provider.

```bash
export UNSLOTH_API_KEY=sk-unsloth-YOUR_KEY
mini-agent --provider unsloth "What is Unsloth?"
```

- A `model` set in your config or `--model` overrides the Unsloth default.
- The context budget is read from the server: the model's `context_length` in `/v1/models`
  (Unsloth Studio), else `/props` (`n_ctx`). Note it is the server's maximum (e.g. 200k): history
  is only trimmed past 70% of that, so long sessions get slower. Set `"context_tokens": 32768` (or
  `--context`) to keep the agent lean; the config value always wins.
- In the REPL, `/provider unsloth` switches the base URL, model and key together (it uses your
  config's `base_url`/`model` if the config's `provider` is `unsloth`, else Unsloth's defaults), and
  `/provider openai` switches back. A key from env `UNSLOTH_API_KEY` is only sent to the unsloth
  provider; a key from `--api-key`/config `"api_key"` is sent to whichever provider you use. `/base
  <url>` only changes the URL, so the key follows the provider, not the URL.

### `simple` — LM Studio's "responses" endpoint

For the `/api/v1/chat` endpoint (takes `system_prompt` + a single `input` string, returns
`output[]`). This endpoint has **no native tools/streaming**, so the agent flattens the conversation
into one string and extracts tool calls from the text (less reliable). Use it only when you need
exactly that endpoint:

```bash
mini-agent --provider simple --model qwen/qwen4-35b-a3b "..."
# default base-url http://localhost:1234
```

> With LM Studio, prefer `openai` + `/v1` for native tools + streaming.

## What tools the agent has

| Tool         | Does                                   | Asks to confirm |
|--------------|----------------------------------------|:---:|
| `read_file`  | read a text file, lines numbered (large files: in parts, `offset`/`limit`) | no |
| `list_dir`   | list a directory                       | no |
| `grep`       | regex search (ripgrep, with `grep` fallback), returns `file:line:text`, max 100 lines | no |
| `glob`       | find files by name pattern (`**/*.py`), max 100 results | no |
| `write_file` | create/overwrite a file, `append` to write in parts; creates parent dirs (cwd only) | **yes** |
| `edit_file`  | replace `old`→`new` (cwd only)          | **yes** |
| `run_bash`   | run a shell command (`bash -lc`), default timeout 120s (`timeout` up to 600); `background=true` to run in the background | **yes** |
| `job`        | background jobs: `list` · `output` (log tail) · `stop` | no |

### Long-running commands, servers, watchers

`run_bash` used to wait for the command to exit on its own, so `npm run dev` or
`python -m http.server` hung the agent forever; `server &` also hung, because the background process
kept the output open. Now:

- **Timeout** — normal commands run at most 120s (the model passes `timeout` up to 600s for long
  builds). On timeout the command and its child processes are stopped, and the model gets the output
  so far plus a reminder to use `background=true` if it is a server.
- **Background** — `run_bash` with `background=true` starts the command, waits 3s, then returns the
  job id plus the first few log lines (startup errors such as a busy port show immediately). The
  model uses the `job` tool to read the log and stop the job; the system prompt tells it: run the
  server in the background → check it with `curl` → stop it when done (unless you want to keep it)
  → **finish with a report**: what it did, what is still running (job, port), what is left.
- **`server &` in a normal command** no longer hangs; processes it leaves behind are stopped when
  the command finishes, and the model is reminded to use `background=true`.
- **Progress** — a command running longer than 1s shows a dim line `⏳ 12s · <latest output line>`,
  and when done `↳ exit 0 · 4.1s`.
- **Ctrl-C** while a command runs: stops that command and returns to the prompt (the remaining
  tool calls in the turn don't run). Background jobs are unaffected.
- **`/jobs`** — list jobs; `/jobs log <id>` shows the log; `/jobs stop <id|all>` stops them.
- **Quitting the agent** (Ctrl-D, `/quit`, closing the terminal window) → all background jobs are
  stopped, and it prints which ones. No more orphaned servers holding ports.

Command output goes to a temporary log file (a `mini-agent-<pid>` folder in `$TMPDIR`, removed on
exit), with stdout and stderr merged in the order they were printed. Commands can't read stdin (a
command asking y/n gets EOF instead of hanging).

### Truncated tool calls (HTTP 500 from LM Studio)

With a small context, if the model tries to write **a whole large file in one tool call**, the reply
can run out of room midway → the JSON arguments are cut off. LM Studio re-reads the arguments of
every old tool call in the history, and on broken JSON returns **500 Internal Server Error** (an
HTML page). mini-agent handles it like this:

- It detects broken arguments (together with `finish_reason: "length"`) → **doesn't run** the tool,
  prints `⚙ run_bash(…) — arguments cut off, not run`.
- It stores the arguments in the history as a valid `{}` → the next request no longer gets a 500.
- It tells the model roughly how many tokens are left for one reply and to write in parts
  (`write_file`, then `write_file` with `append=true`). The system prompt also warns about this up
  front for files longer than ~150 lines.

If you still get an HTML-page HTTP 500, the real cause is in LM Studio's log (**Developer → Logs**).

### File-write safety

`write_file` and `edit_file` can **only write inside the current directory**; absolute paths and
`..` that escape are blocked. `edit_file` requires `old` to match (see the tolerant matching above)
and (unless `replace_all`) to occur exactly once, so edits are deliberate rather than overwriting
the whole file.

> ⚠️ Note: `run_bash` is **not** limited to the cwd — it runs any shell command. Its guard is the
> **confirmation prompt** before each command; `--yolo` skips it, so only use `--yolo` when you
> trust the model and the task.

### Granting permissions (fewer prompts)

Each prompt has 3 choices: `y` (allow this time) · `N` (deny) · **`a` (always — allow that tool
kind for the rest of the session)**. Press `a` once for `run_bash` and it stops asking about bash
until you quit.

To pre-approve from the start, add `auto_approve` to the config:

```json
{ "...": "...", "auto_approve": ["write_file", "edit_file"] }
```

- `write_file`, `edit_file` — safe to auto-approve (locked to the cwd).
- Add `"run_bash"` to stop being asked about shell commands — **less safe**, think twice.
- `--yolo` = approve everything for one run (the heavy-handed option).

Each new session asks again from scratch (except what is in `auto_approve`) — safe by default.

## How the loop works

1. Send the conversation + tool list to `/chat/completions` with `stream: true`.
2. Read the SSE: print text as tokens arrive while accumulating `tool_calls`.
3. If there are `tool_calls` → run each tool → push the results back → repeat.
4. If there is only text → the turn ends (the text was already printed in realtime).

## Compared to opencode — have / not yet

| Feature | mini-agent | Notes |
|---|:---:|---|
| Tool calling (read/write/bash…) | ✅ | native OpenAI + text fallback |
| Search tools (`grep`, `glob`) | ✅ | ripgrep-based, auto-approved, capped |
| Realtime streaming | ✅ | `openai` provider |
| Rules / agent files | ✅ | `AGENTS.md`, `CLAUDE.md`, `.mini-agent/rules.md` |
| Skills (progressive disclosure) | ✅ | `.mini-agent/skills/*.md` + global |
| Config file | ✅ | `~/.config/mini-agent/config.json` |
| Global install | ✅ | `cargo install --path .` |
| Multiple providers | ✅ | `openai`, `simple`, `unsloth`, custom via `"providers"`; `/provider` switches |
| Sending images (vision) | ✅ | `--image` / `/img`, needs a vision model |
| MCP (stdio + HTTP) | ✅ | load tools from external servers, `<server>__<tool>` |
| Sub-agents | ✅ | `spawn_agent`, own context, parallel by context, read-only |
| REPL: `@file` + slash commands | ✅ | insert files, `/model` `/clear` `/tools`… |
| Dropdown suggestions while typing (Tab) | ✅ | `reedline` — `@file` / `/cmd` / `/think` `/model` value menus, with descriptions |
| Pick list for model / think | ✅ | `/model`, `/think` with no argument — ↑↓ Enter, type to filter (`crossterm`) |
| Drag and drop files / images | ✅ | accepts pasted terminal paths; large images auto-downscaled |
| REPL command history | ✅ | `reedline` — ↑↓, Ctrl-R, saved to a file |
| Ctrl-C cancels while streaming | ✅ | SIGINT cuts the reply or running command, doesn't exit the app |
| Esc Esc stops the running turn | ✅ | cbreak + key-reader thread; returns to the prompt, keeps typed text |
| Long-running commands / servers | ✅ | timeout, `background=true` + `job` tool, `/jobs`, all stopped on exit |
| Context management | ✅ | auto-detect budget, cap tool output, batch trimming, progress notes when full, `/compact` |
| Thinking level + show thinking | ✅ | `reasoning_effort`, `/think`, dim `💭` |
| Environment block, numbered lines, tolerant edits | ✅ | see "Environment, line numbers, tolerant edits, sampling, stats" |
| Per-turn statistics | ✅ | `"stats": true` |

## Future directions

- **More tools**: `apply_patch` (edit by diff instead of overwriting the whole file).
- **Save/restore sessions**: save the whole conversation to a file for `--resume` later (only the
  typed-line history is saved today).
- **Safety**: allow/deny lists for shell commands (`run_bash` isn't cwd-limited today).
- More in [REVIEW.md](REVIEW.md): plan mode + todo, verify hooks, small-model routing, repo map.

All the logic lives in `src/main.rs` — read it top to bottom and you'll understand it.

## License

[MIT](LICENSE)
