# Xử lý sự cố

| Triệu chứng | Cách xử lý |
|---|---|
| Agent lặp mãi, đọc đi đọc lại một file | **Esc Esc**, rồi `/compact` hoặc chỉ rõ việc tiếp theo. Context nhỏ quá thì tăng Context Length trong LM Studio |
| Lỡ bấm Ctrl-Z, zsh báo `suspended` | `fg` để quay lại; hoặc `kill %1`. Lần sau dùng Esc Esc |
| `error sending request for url …` | server LLM chưa chạy, hoặc sai `base_url` (LM Studio: `http://localhost:1234/v1`) |
| `[…: server không có model tên này]` | sai tên model — gõ `/model` để chọn từ danh sách |
| Model trả lời bằng chữ mà không gọi tool | model không hỗ trợ tool calling, hoặc đang dùng `simple` — chuyển `"provider": "openai"`, dùng model lớn hơn |
| `Context size has been exceeded` | context LM Studio quá nhỏ cho số sub-agent song song — tăng Context Length hoặc đặt `"parallel_agents": 1` |
| HTTP 500 dạng trang HTML | xem log LM Studio (**Developer → Logs**). Nếu do model ghi file quá lớn một lần, agent tự sửa và bảo model ghi từng phần |
| Ảnh bị bỏ qua | cần model vision + provider `openai` |
| Lần đầu sau khi đổi model rất chậm | LM Studio đang load model — đợi một lần |
| Cổng vẫn bị chiếm sau khi thoát | job nền đã được dừng khi thoát; nếu agent bị kill -9 thì tự tìm: `lsof -i :3000` |
