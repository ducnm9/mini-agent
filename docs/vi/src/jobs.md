# Server và lệnh chạy lâu

Agent không bị treo vì `npm run dev` hay một server:

- Lệnh thường chạy tối đa **120 giây** (model tự xin tới 600 giây cho build dài). Hết giờ
  lệnh bị dừng và model được nhắc chạy nền nếu đó là server.
- Server / watcher được chạy **nền**: agent khởi động, chờ 3 giây xem log đầu, thử bằng
  `curl`, rồi báo cáo cho bạn: đã làm gì, cái gì đang chạy (job, cổng).
- Bạn tự quản lý:

  ```
  › /jobs
    1 · running · 2m05s · npm run dev
  › /jobs log 1
  › /jobs stop 1        (hoặc /jobs stop all)
  ```

- **Thoát agent** (Ctrl-D, `/quit`, đóng cửa sổ terminal) → mọi job nền bị dừng, không còn
  server mồ côi chiếm cổng.

Lệnh chạy không có bàn phím: lệnh nào hỏi `y/n` sẽ nhận "hết input" thay vì treo chờ. Nên
nhờ agent dùng cờ không-hỏi (`-y`, `--yes`, `CI=1`…).
