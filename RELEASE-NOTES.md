# Pillfer 0.2.12

## Tiếng Việt

- Sửa lỗi mở Photo Booth trên Windows do gọi camera từ sai luồng (0x8001010E).
- Khi camera không mở được, chọn **Quyền camera** để xem cài đặt Windows. Nếu Windows chặn quyền, cho phép ứng dụng máy tính truy cập camera rồi quay lại chọn **Thử lại**.
- Đã kiểm thử bằng ảnh mẫu. Chưa xác minh với webcam vật lý.

## English

- Fixed a Photo Booth threading error on Windows (0x8001010E).
- If the camera fails to open, select **Camera permissions** to review Windows privacy settings. Allow desktop apps to access the camera if blocked, then select **Retry**.
- Tested with sample images. Physical webcam verification is pending.

Use pillfer-setup-x64.exe to install or pillfer-win-x64.exe to run directly. The binaries are unsigned. Check SHA256SUMS.txt before running.
