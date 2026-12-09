# Cấu hình lần đầu

Tạo file `~/.config/mini-agent/config.json`:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "reasoning_effort": "low",
  "auto_approve": ["write_file", "edit_file"]
}
```

Vậy là đủ. Các khoá khác đều có mặc định hợp lý:

| Khoá | Mặc định | Ý nghĩa |
|---|---|---|
| `provider` | `openai` | provider dùng khi khởi động: `openai` (khuyên dùng), `simple` (`/api/v1/chat` của LM Studio), `unsloth`, hoặc tên trong `providers` |
| `providers` | — | các server của bạn, mỗi cái có `base_url`, `model`, `api_key`, `context_tokens` riêng — xem [Provider](providers.md) |
| `base_url` | Ollama `http://localhost:11434/v1` | địa chỉ server; LM Studio là `http://localhost:1234/v1` |
| `model` | — | tên model đúng như server gọi |
| `reasoning_effort` | (model tự chọn) | mức suy nghĩ: `none`, `low`, `medium`, `high` — xem [mục 10](thinking.md) |
| `show_thinking` | `true` | hiện phần model đang nghĩ (chữ mờ) |
| `context_tokens` | tự hỏi LM Studio, không được thì 8192 | ngân sách context, đặt tay khi dùng Ollama… |
| `auto_approve` | `[]` | tool được tự duyệt, không hỏi — xem [mục 7](tools-approvals.md) |
| `yolo` | `false` | tự duyệt **mọi** tool (cẩn thận) |
| `max_steps` | `30` | số bước tối đa mỗi lượt trước khi hỏi chạy tiếp |
| `parallel_agents` | `3` | số sub-agent chạy cùng lúc tối đa; `0` = tắt sub-agent |
| `mcp` | — | nạp thêm tool từ MCP server — xem [mục 14](customizing.md#mcp) |

**Thứ tự ưu tiên:** cờ dòng lệnh > biến môi trường > file config > mặc định.

| Cờ | Biến môi trường | Tương ứng |
|---|---|---|
| `--provider` | `LLM_PROVIDER` | `provider` |
| `--base-url` | `LLM_BASE_URL` | `base_url` |
| `--model` | `LLM_MODEL` | `model` |
| `--context` | `LLM_CONTEXT` | `context_tokens` |
| `--think` | `LLM_THINK` | `reasoning_effort` |
| `--yolo` | — | `yolo` |
| — | `MINI_AGENT_CONFIG` | đường dẫn file config khác |
