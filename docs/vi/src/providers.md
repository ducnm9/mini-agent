# Provider: LM Studio và Unsloth

mini-agent có ba provider dựng sẵn:

| Provider | Giao thức | Địa chỉ mặc định | Cần key |
|---|---|---|---|
| `openai` | OpenAI-compatible `/v1/chat/completions` | `base_url` của bạn (LM Studio: `http://localhost:1234/v1`) | không |
| `simple` | LM Studio `/api/v1/chat` | `base_url` của bạn | không |
| `unsloth` | OpenAI-compatible, Bearer key | `http://127.0.0.1:8888/v1` | **có** |

## Dùng LM Studio và Unsloth song song

Giữ cấu hình LM Studio ở cấp trên cùng, thêm một mục đặt tên theo provider:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "unsloth": {
    "api_key": "sk-unsloth-KEY_CUA_BAN",
    "base_url": "http://127.0.0.1:8888/v1",
    "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S"
  }
}
```

Quy tắc:

- `base_url`, `model`, `api_key`, `context_tokens` ở cấp trên cùng **chỉ áp dụng
  cho provider ghi trong `"provider"`**, không bị mang sang provider khác.
- Mục đặt tên theo provider sẽ ghi đè khi dùng provider đó.
- Key chỉ được gửi tới đúng provider của nó.
- `reasoning_effort` trong mục chỉ có tác dụng lúc khởi động (`--provider unsloth`),
  không có tác dụng khi đổi bằng `/provider`.

## Provider tự đặt (mọi server tương thích OpenAI)

Tên khác sẽ là provider tự đặt (giao thức OpenAI). Khai báo trong `"providers"`
của config mặc định, rồi dùng `--provider <tên>` hoặc `/provider <tên>`:

```json
{
  "provider": "openai",
  "base_url": "http://localhost:1234/v1",
  "model": "qwen/qwen4-35b-a3b",
  "providers": {
    "splash": {
      "base_url": "http://127.0.0.1:8000/v1",
      "model": "unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M",
      "context_tokens": 65536,
      "api_key": "tuy-chon"
    }
  }
}
```

Quy tắc giống `unsloth`: mỗi provider có base URL, model, key và context riêng,
không lẫn sang provider khác. Mẹo: nếu server báo context rất lớn (ví dụ 1M),
hãy tự đặt `context_tokens`.

## Chuyển provider

Khởi động bằng Unsloth:

```bash
mini-agent --provider unsloth
```

Hoặc trong REPL gõ `/provider unsloth` và `/provider openai`. Mỗi lần chuyển đổi
base URL, model và key cùng lúc rồi đọc lại kích thước context. Bạn sẽ thấy dòng
`[provider = unsloth · base = … · model = … · ctx 200k]`.

## Kích thước context

Agent hỏi server: thông tin model của LM Studio, rồi `/v1/models` (`context_length`),
rồi `/props`. Không tìm thấy thì dùng 8192. `context_tokens` (hoặc `--context`)
luôn được ưu tiên.

> Cửa sổ 200k nghĩa là agent chỉ bắt đầu cắt bớt khi gần 140k token. Với model đã
> lượng tử hoá, phiên dài có thể chậm từ rất sớm. Nếu vậy, đặt `"context_tokens": 32768`.

## Xử lý sự cố

| Triệu chứng | Nguyên nhân |
|---|---|
| Context hiện `8k` trên Unsloth | chưa có API key nên `/v1/models` trả 401; thêm `api_key` |
| Lỗi `401` | key sai hoặc thiếu trong mục `unsloth` |
| Unsloth dùng tên model của LM Studio | bạn để giá trị Unsloth ở cấp trên cùng; chuyển vào mục `"unsloth"` |

Xem thêm: [đánh giá thực tế mini-agent + Unsloth](https://github.com/ducnm9/mini-agent/blob/main/docs/REVIEW-unsloth.md) (tiếng Anh).
