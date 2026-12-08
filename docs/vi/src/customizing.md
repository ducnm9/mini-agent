# Tuỳ biến: rules, skills, MCP

## Rules cho từng dự án

Đặt một trong các file sau ở thư mục gốc dự án — agent đọc khi khởi động (thấy dòng
`[rules: AGENTS.md]`):

1. `AGENTS.md`
2. `.mini-agent/rules.md`
3. `CLAUDE.md`

Viết vào đó những gì bạn muốn agent luôn nhớ: cách build / test, quy ước code, thư mục
không được đụng…

```markdown
# Quy ước dự án
- Build: `cargo build`; test: `cargo test`. Chạy test trước khi báo xong.
- Không sửa file trong `migrations/` đã chạy.
- Thông báo lỗi cho người dùng viết bằng tiếng Việt.
```

## Skills

Skill là một file `.md` hướng dẫn cách làm một loại việc. Đặt trong `.mini-agent/skills/`
(theo dự án) hoặc `~/.config/mini-agent/skills/` (dùng chung):

```markdown
---
name: release
description: Các bước phát hành phiên bản mới
---
1. Tăng version trong Cargo.toml
2. Cập nhật CHANGELOG.md
3. ...
```

Agent chỉ nạp tên + mô tả; khi gặp việc khớp nó mới đọc toàn bộ skill.

## MCP

Nạp thêm tool từ MCP server (stdio hoặc HTTP), khai báo trong config:

```json
{
  "mcp": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/duong/dan/cho/phep"]
    },
    "remote": {
      "url": "http://127.0.0.1:3333/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

Tool hiện ra với tên `<server>__<tool>` (vd `filesystem__read_file`) và luôn hỏi xác nhận
trước khi chạy (trừ khi `--yolo`). Cần provider `openai`.
