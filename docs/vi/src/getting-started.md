# Bắt đầu dùng

Luôn `cd` vào thư mục dự án trước: agent làm việc **trong thư mục hiện tại**.

**Hỏi một câu rồi thoát (one-shot):**

```bash
mini-agent "đọc src/main.rs và tóm tắt nó làm gì"
```

**Chat liên tục (REPL)** — cách dùng chính:

```bash
mini-agent
```

```
mini-agent · openai · model=qwen/qwen4-35b-a3b · ctx=32k (auto) · think=low · …
[1.7k/32k] › thêm route /health trả về "ok" rồi chạy test
```

Con số `[1.7k/32k]` ở dấu nhắc là **context đã dùng / ngân sách**. Khi số bên trái gần
bằng bên phải, agent sẽ tự thu gọn — xem [mục 11](context.md).

Trong lúc làm việc bạn sẽ thấy:

| Dòng | Nghĩa |
|---|---|
| `💭 …` (chữ mờ) | model đang suy nghĩ |
| `⚙ read_file({"path":"src/app.rs"})` | agent gọi một tool |
| `? Run: cargo test [y/N/a=always]` | agent xin phép — bạn trả lời |
| `⏳ 12s · <dòng output mới nhất>` | lệnh đang chạy |
| `↳ exit 0 · 4.1s` | lệnh chạy xong |
| `[📎 …]` | file / ảnh đã được đính kèm |

Thoát: **Ctrl-D** hoặc `/quit`.
