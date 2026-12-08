# Sub-agent chạy song song

Với việc cần đọc nhiều file hoặc lệnh in output dài, agent chính có thể giao cho
**sub-agent**: mỗi cái có context riêng, chỉ trả về bản tóm tắt ngắn có `file:dòng`. Nhờ
vậy agent chính giữ context nhỏ và nhanh. Nhiều sub-agent trong cùng một lượt chạy song
song:

```
╭ 3 sub-agent, 3 chạy cùng lúc · context mỗi cái ~9.6k
  [1] tìm route admin         ⚙ read_file {"path":"src/routes.rs"} · 12s
  [2] tóm tắt lỗi cargo build  ✓ 41s
  [3] tìm chỗ hash mật khẩu    💭 đang nghĩ · 20s
╰ sub-agent xong · 58s
```

- Sub-agent **chỉ đọc** (đọc file, liệt kê, chạy lệnh) — không sửa file, nên không bao giờ
  ghi đè nhau. Lệnh shell của chúng vẫn hỏi bạn, có ghi `[sub-agent 2]`.
- Số chạy cùng lúc tự tính theo context: 8k → lần lượt từng cái; 16k → 1–2; 32k → 3.
- Muốn agent dùng sub-agent, cứ nói thẳng: *"dùng sub-agent tìm song song…"*.
- Config `"parallel_agents": 1` = luôn lần lượt; `0` = tắt hẳn.
