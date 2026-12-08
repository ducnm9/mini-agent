# Bảng tra nhanh

```
mini-agent                         mở REPL
mini-agent "việc cần làm"          làm một việc rồi thoát
mini-agent --image a.png "..."     gửi kèm ảnh
mini-agent --model X --think high  đổi model / mức nghĩ cho lần chạy này

Tab        gợi ý /lệnh, @file, giá trị
@file      chèn nội dung file
Esc Esc    dừng việc đang làm (Ctrl-C cũng được)
Ctrl-D     thoát

y / n / a  cho phép / từ chối / luôn cho phép tool này

/model  /think  /compact  /clear  /jobs  /img  /tools  /yolo  /help
```

File cấu hình: `~/.config/mini-agent/config.json` ·
Lịch sử câu gõ: `~/.config/mini-agent/history.txt` ·
Chi tiết kỹ thuật: `README.vi.md` ở thư mục gốc dự án (tiếng Anh: `README.md`)
