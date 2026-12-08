# Gửi ảnh

Cần **model vision** (vd qwen4 trong LM Studio) và provider `openai`.

```bash
mini-agent --image shot.png "Ảnh này có lỗi gì?"
mini-agent --image a.png --image b.png "So sánh 2 thiết kế"
```

Trong REPL: **kéo thả ảnh** vào terminal rồi gõ câu hỏi, hoặc `/img ./diagram.png giải thích`.
Hỗ trợ png, jpg, jpeg, gif, webp. Ảnh lớn (vd chụp màn hình Retina) được tự thu nhỏ còn
cạnh dài 1280px trên macOS — một ảnh Retina nguyên bản tốn ~4k token, gần nửa context 8k.
