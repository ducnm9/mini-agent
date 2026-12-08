# Troubleshooting

| Symptom | What to do |
|---|---|
| The agent loops, reading the same file again and again | **Esc Esc**, then `/compact` or say exactly what to do next. If the context is too small, raise Context Length in LM Studio |
| You pressed Ctrl-Z and zsh says `suspended` | `fg` to go back, or `kill %1`. Use Esc Esc next time |
| `error sending request for url …` | the LLM server isn't running, or `base_url` is wrong (LM Studio: `http://localhost:1234/v1`) |
| `[…: server không có model tên này]` (no such model on the server) | wrong model name — type `/model` and pick from the list |
| The model answers in text and never calls tools | the model doesn't support tool calling, or you're on `simple` — use `"provider": "openai"` and a larger model |
| `Context size has been exceeded` | LM Studio's context is too small for that many parallel sub-agents — raise Context Length or set `"parallel_agents": 1` |
| HTTP 500 as an HTML page | check the LM Studio log (**Developer → Logs**). If it came from the model writing a huge file in one go, the agent repairs it and tells the model to write in parts |
| Images are ignored | needs a vision model and the `openai` provider |
| The first message after switching models is very slow | LM Studio is loading the model — only the first time |
| A port is still busy after exiting | background jobs are stopped on exit; if the agent was `kill -9`ed, find it yourself: `lsof -i :3000` |
