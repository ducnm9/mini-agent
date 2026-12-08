# Gõ trong REPL

| Phím / cú pháp | Tác dụng |
|---|---|
| **Enter** | gửi |
| **Tab** | mở menu gợi ý: lệnh `/…`, giá trị cho `/think` `/model`, tên file sau `@` |
| **↑ / ↓** | duyệt câu đã gõ (lưu giữa các phiên) |
| **Ctrl-R** | tìm trong lịch sử câu đã gõ |
| **Ctrl-A / Ctrl-E** | về đầu / cuối dòng |
| **Ctrl-W** | xoá một từ |
| **Ctrl-C** | đang gõ: xoá dòng. Agent đang chạy: dừng (như Esc Esc) |
| **Esc Esc** | dừng việc agent đang làm — xem [mục 5](stopping.md) |
| **Ctrl-D** | thoát |

**Nhắc tới file bằng `@`** — nội dung file được chèn vào câu hỏi:

```
› @Cargo.toml tên package là gì?
› giải thích @src/main.rs và @README.md
› @main.rs có hàm nào xử lý lỗi?        ← chỉ cần tên, agent tự tìm trong thư mục
```

Gõ `@` + vài chữ rồi **Tab** để chọn file từ danh sách.

**Kéo thả file** — kéo file từ Finder thả vào cửa sổ terminal, terminal dán đường dẫn vào
dòng đang gõ; gõ tiếp câu hỏi rồi Enter:

```
› /Users/me/Desktop/Screenshot\ 2026-12-08\ at\ 10.15.32 AM.png lỗi gì đây?
[📎 ảnh /Users/me/Desktop/Screenshot 2026-12-08 at 10.15.32 AM.png]
```

Ảnh được gửi dạng ảnh, file khác được chèn nội dung như `@file`. Hoạt động với
Terminal.app, iTerm2, Ghostty, VS Code.

**Dán nhiều dòng** (log, đoạn code) — cả đoạn nằm trong ô nhập, không bị gửi từng dòng.
Enter để gửi.
