# Lệnh slash

Gõ `/` rồi **Tab** để xem menu có mô tả.

| Lệnh | Việc |
|---|---|
| `/model` | mở danh sách model trên server (↑↓, Enter chọn, Esc huỷ, gõ chữ để lọc) |
| `/model <tên>` | đổi model ngay |
| `/think` | mở danh sách mức suy nghĩ |
| `/think low` · `none` · `medium` · `high` · `default` | đặt mức suy nghĩ |
| `/think hide` · `/think show` | ẩn / hiện phần model đang nghĩ |
| `/compact` | thu gọn hội thoại thành ghi chú tiến độ — giải phóng context mà vẫn giữ mạch việc |
| `/clear` | xoá hội thoại, bắt đầu lại từ đầu |
| `/jobs` | xem các tiến trình chạy nền |
| `/jobs log <id>` | xem log cuối của một job |
| `/jobs stop <id>` · `/jobs stop all` | dừng một / tất cả job |
| `/img <ảnh> <câu hỏi>` | gửi kèm ảnh (hoặc chỉ cần kéo thả) |
| `/tools` | liệt kê tool agent đang có |
| `/yolo` | bật / tắt tự duyệt mọi tool |
| `/provider [tên]` | đổi provider (base URL, model và key cùng lúc); không tham số: liệt kê |
| `/base <url>` | đổi địa chỉ server |
| `/help` · `/quit` | trợ giúp · thoát |

Danh sách `/model` lấy từ server; với LM Studio nó cho biết model nào là vision, đã load
chưa và context bao nhiêu. Chọn model chưa load thì LM Studio tự load ở câu đầu — lần đó
sẽ chậm.
