# Provider: LM Studio, Unsloth và của riêng bạn

Đặt mọi server trong `"providers"`; `"provider"` chọn cái dùng khi khởi động.
Thiết lập chung cho tất cả (`reasoning_effort`, `auto_approve`…) để ở cấp trên cùng.

```json
{
  "provider": "lmstudio",
  "reasoning_effort": "low",
  "auto_approve": ["write_file", "edit_file"],
  "providers": {
    "lmstudio": { "base_url": "http://localhost:1234/v1", "model": "qwen/qwen4-35b-a3b" },
    "unsloth":  { "api_key": "sk-unsloth-KEY_CUA_BAN", "base_url": "http://127.0.0.1:8888/v1", "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S" },
    "splash":   { "base_url": "http://127.0.0.1:8000/v1", "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M", "context_tokens": 65536 }
  }
}
```

Mỗi mục có thể chứa `base_url`, `model`, `api_key`, `context_tokens` (và `reasoning_effort`,
chỉ có tác dụng lúc khởi động). Không lẫn giữa các mục: key của mục nào chỉ gửi cho mục đó.

Tên do bạn đặt. Tất cả dùng giao thức OpenAI, trừ `simple` dựng sẵn (`/api/v1/chat` của
LM Studio). `unsloth` là preset: không có mục thì mặc định `http://127.0.0.1:8888/v1` và cần API key.

> Cách viết cũ (`base_url`/`model` ở cấp trên cùng cộng mục `"unsloth": {...}`) vẫn dùng được.

## Chuyển provider

```bash
mini-agent --provider splash
```

Hoặc trong REPL: gõ `/provider` rồi Tab để xem danh sách, sau đó `/provider unsloth`.
Mỗi lần chuyển đổi base URL, model và key cùng lúc rồi đọc lại context:
`[provider = unsloth · base = … · model = … · ctx 200k]`.

## Kích thước context

Agent hỏi server: thông tin model của LM Studio, rồi `/v1/models` (`context_length`), rồi
`/props`; không có thì 8192. `context_tokens` (hoặc `--context`) luôn được ưu tiên.

> Cửa sổ 200k hay 1M nghĩa là chỉ bắt đầu cắt bớt khi tới khoảng 70%. Với model đã lượng tử
> hoá, phiên dài có thể chậm từ rất sớm. Đặt `"context_tokens": 32768` hoặc `65536`.

## Xử lý sự cố

| Triệu chứng | Nguyên nhân |
|---|---|
| Context hiện `8k` trên Unsloth | chưa có API key nên `/v1/models` trả 401; thêm `api_key` |
| Lỗi `401` | key sai hoặc thiếu trong mục của provider đó |
| Tab `/provider` không thấy tên mới | mở lại REPL sau khi sửa config |

Xem thêm: [đánh giá thực tế mini-agent + Unsloth](https://github.com/ducnm9/mini-agent/blob/main/docs/REVIEW-unsloth.md) (tiếng Anh).
