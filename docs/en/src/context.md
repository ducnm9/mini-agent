# Context: keeping the agent fast

The *context* is how much text the model reads at every step. The fuller it is, the slower
the model and the more it forgets. mini-agent handles this for you:

- **Knows its budget** — asks LM Studio how much context the loaded model has (change it in
  LM Studio and the agent follows). For Ollama and others, set `"context_tokens"`.
- **Tool results are capped** — big files are read in parts; long command output keeps the
  start and the end.
- **Compacts by itself** — past 70%, old tool results are shortened. If it is still full,
  the model **writes progress notes** (what is done, what it found at `file:line`, the next
  step) and those notes replace the old history. You will see
  `[context: 31k → 2.4k, lịch sử cũ đã thay bằng ghi chú tiến độ]` ("old history replaced by progress notes").
- **`/compact`** — do that compaction yourself, any time.
- **`/clear`** — wipe everything when you switch to unrelated work.

## Suggested LM Studio settings

When loading the model (the gear next to its name):

| Option | Set to | Why |
|---|---|---|
| Context Length | **16384 – 32768** | enough for multi-step work; 32k allows 3 parallel sub-agents |
| Flash Attention | **on** | faster, less memory |
| K/V Cache Quantization | **Q8_0** | context memory roughly halved, quality nearly unchanged |
| GPU Offload | **max** | layers pushed to the CPU are what really slows things down |
