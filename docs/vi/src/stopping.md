# Dừng agent: Esc Esc

Khi agent đang làm mà bạn muốn dừng — nó đi sai hướng, lặp lại, hay lệnh chạy quá lâu:

1. Bấm **Esc** → hiện `[Esc lần nữa để dừng]`.
2. Bấm **Esc** lần nữa trong vòng 2 giây → `⏹ đã dừng — gõ tiếp để chat`.

Dừng được ở mọi lúc: model đang nghĩ hoặc đang trả lời, lệnh shell đang chạy (cả các tiến
trình con của nó), sub-agent đang chạy, hay đang chờ bạn trả lời `[y/N]`. Sau đó bạn
**chat tiếp bình thường** — lịch sử hội thoại vẫn còn, nên có thể nói luôn
"đừng sửa file đó, làm cách khác".

- **Ctrl-C** làm y như vậy, bấm một lần là đủ.
- Chữ bạn gõ trong lúc agent đang chạy không mất: khi agent dừng / xong, nó hiện sẵn ở dấu
  nhắc.
- Dừng **không** tắt các server chạy nền — dùng `/jobs stop` (xem [mục 8](jobs.md)).
- ⚠️ **Đừng dùng Ctrl-Z**: nó chỉ *tạm treo* agent (zsh báo `suspended`), tiến trình vẫn
  nằm đó. Lỡ bấm rồi thì gõ `fg` để quay lại, hoặc `kill %1` để tắt hẳn.
