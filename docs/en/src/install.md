# Install

**You need**

- [Rust](https://rustup.rs) (to build).
- An LLM server with an OpenAI-compatible API. **LM Studio** is recommended:
  1. Download a model that supports **tool calling** (e.g. `qwen/qwen4-35b-a3b`, a Qwen
     Coder). Very small models often call tools wrongly.
  2. **Developer** tab → start the server (default `http://localhost:1234`).
  3. Load the model with the settings suggested in [section 11](context.md#suggested-lm-studio-settings).

  Ollama works too: `ollama pull qwen2.5-coder:7b && ollama serve`.

**Install straight from GitHub**

```bash
cargo install --git https://github.com/ducnm9/mini-agent
```

To update, run the same command again with `--force`.

**Or build from source** (to read / change the code)

```bash
git clone https://github.com/ducnm9/mini-agent.git
cd mini-agent
cargo install --path .
```

After changing the code, run `cargo install --path . --force` again.

Either way the `mini-agent` command lands in `~/.cargo/bin` (make sure it is on your `PATH`).

Check:

```bash
mini-agent --help
```
