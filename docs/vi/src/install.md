# Cài đặt

**Cần có**

- [Rust](https://rustup.rs) (để build).
- Một server LLM đang chạy, có API chuẩn OpenAI. Khuyên dùng **LM Studio**:
  1. Tải model có hỗ trợ **tool calling** (vd `qwen/qwen4-35b-a3b`, Qwen Coder).
     Model quá nhỏ hay gọi tool sai.
  2. Tab **Developer** → bật server (mặc định `http://localhost:1234`).
  3. Load model với các tuỳ chọn gợi ý ở [mục 11](context.md#cài-đặt-lm-studio-gợi-ý).

  Dùng Ollama cũng được: `ollama pull qwen2.5-coder:7b && ollama serve`.

**Cài thẳng từ GitHub**

```bash
cargo install --git https://github.com/ducnm9/mini-agent
```

Cập nhật bản mới: chạy lại lệnh đó, thêm `--force`.

**Hoặc build từ mã nguồn** (khi muốn đọc / sửa code)

```bash
git clone https://github.com/ducnm9/mini-agent.git
cd mini-agent
cargo install --path .
```

Sau khi sửa code, chạy lại `cargo install --path . --force`.

Lệnh `mini-agent` được cài vào `~/.cargo/bin` (thư mục này cần nằm trong `PATH`).

Kiểm tra:

```bash
mini-agent --help
```
