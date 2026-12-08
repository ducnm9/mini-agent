# Images

Needs a **vision model** (e.g. qwen4 in LM Studio) and the `openai` provider.

```bash
mini-agent --image shot.png "What is wrong in this screenshot?"
mini-agent --image a.png --image b.png "Compare these two designs"
```

In the REPL: **drag an image** onto the terminal and type your question, or
`/img ./diagram.png explain this`. Supports png, jpg, jpeg, gif and webp. Large images
(e.g. Retina screenshots) are shrunk to 1280px on the long side on macOS — a full Retina
screenshot costs ~4k tokens, about half of an 8k context.
