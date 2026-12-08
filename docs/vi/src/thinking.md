# Mức suy nghĩ (think)

Model suy luận (như qwen4) nghĩ trước khi trả lời. Nghĩ nhiều thì đúng hơn nhưng chậm hơn.

| Mức | Khi nào |
|---|---|
| `none` | nhanh nhất, **dễ sai** khi cần suy luận |
| `low` | **khuyên dùng hằng ngày**: đọc / sửa / chạy lệnh |
| `medium` | gần mặc định của model |
| `high` | bug khó, thiết kế |
| `default` | không gửi gì, để model tự chọn |

Đổi giữa chừng: `/think high` (hoặc `/think` để chọn từ danh sách). Phần suy nghĩ hiện chữ
mờ sau `💭`; không muốn thấy thì `/think hide`. Phần này không lưu vào lịch sử nên không
làm đầy context.
