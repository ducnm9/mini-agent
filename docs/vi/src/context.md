# Context: giữ agent nhanh

*Context* là lượng chữ model phải đọc mỗi bước. Càng đầy thì càng chậm và model càng dễ
quên. mini-agent tự lo việc này:

- **Tự biết ngân sách** — hỏi LM Studio model đang load với context bao nhiêu (đổi trong LM
  Studio là agent theo ngay). Ollama và server khác: đặt `"context_tokens"` trong config.
- **Kết quả tool bị giới hạn** — file lớn đọc từng phần, output lệnh dài giữ đầu + cuối.
- **Tự thu gọn** — vượt 70% thì kết quả cũ được rút gọn. Vẫn đầy thì model **viết ghi chú
  tiến độ** (đã xong gì, tìm thấy gì ở `file:dòng`, bước tiếp theo) và ghi chú đó thay cho
  lịch sử cũ. Bạn sẽ thấy `[context: 31k → 2.4k, lịch sử cũ đã thay bằng ghi chú tiến độ]`.
- **`/compact`** — tự làm việc thu gọn đó bất cứ lúc nào.
- **`/clear`** — xoá hẳn khi chuyển sang việc khác không liên quan.

## Cài đặt LM Studio gợi ý

Khi load model (bánh răng cạnh tên model):

| Tuỳ chọn | Đặt | Vì sao |
|---|---|---|
| Context Length | **16384 – 32768** | đủ cho việc nhiều bước; 32k cho phép 3 sub-agent song song |
| Flash Attention | **bật** | nhanh hơn, ít bộ nhớ hơn |
| K/V Cache Quantization | **Q8_0** | bộ nhớ context giảm ~một nửa, chất lượng gần như không đổi |
| GPU Offload | **tối đa** | đẩy layer sang CPU mới là chỗ chậm thật |
