# Giới hạn bước và báo cáo

Mỗi lần agent hỏi model là một *bước*. Mặc định một lượt tối đa 30 bước. Chạm giới hạn:

```
? Đã chạy 30 bước mà chưa xong. Chạy tiếp thêm 30 bước? [Y/n]
```

- **Enter** — chạy tiếp thêm 30 bước.
- **`n`** — dừng và để model **viết báo cáo**: đã xong gì, chưa xong gì, định làm gì tiếp.
  Gõ `tiếp tục` là nó làm tiếp từ đó.
- **Esc Esc** — dừng ngay, không báo cáo.

Đổi giới hạn: `"max_steps": 50` trong config.
