# Agent làm được gì và khi nào nó hỏi bạn

| Tool | Việc | Hỏi xác nhận? |
|---|---|:---:|
| `read_file` | đọc file (file lớn đọc từng phần) | không |
| `list_dir` | liệt kê thư mục | không |
| `write_file` | tạo / ghi file — **chỉ trong thư mục hiện tại** | có |
| `edit_file` | sửa một đoạn trong file — **chỉ trong thư mục hiện tại** | có |
| `run_bash` | chạy lệnh shell | có |
| `job` | xem log / dừng tiến trình chạy nền | không |
| `spawn_agent` | giao việc cho sub-agent ([mục 12](sub-agents.md)) | không |

Khi agent xin phép:

```
? Run: cargo test [y/N/a=always]
```

- `y` — cho phép lần này.
- `n` hoặc Enter — từ chối; agent được báo và sẽ thử cách khác.
- `a` — cho phép **loại tool này** đến hết phiên (vd bấm `a` cho `run_bash` thì thôi hỏi lệnh shell).
- **Esc Esc** — dừng cả lượt.

**Bớt bị hỏi:** thêm vào config `"auto_approve": ["write_file", "edit_file"]` — an toàn
vì hai tool này không ghi được ra ngoài thư mục dự án. Thêm `"run_bash"` thì không bị hỏi
lệnh shell nữa, nhưng **kém an toàn**: `run_bash` chạy được bất kỳ lệnh nào, ở bất kỳ đâu.
`--yolo` (hoặc `/yolo`) duyệt tất cả — chỉ dùng khi bạn tin task và model.
