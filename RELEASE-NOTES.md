# Pillfer 0.2.13

Bản xem trước dành cho quay demo và kiểm thử Windows.

- Rê chuột lên Đảo để xem CPU, GPU, RAM và mở các tiện ích đã ghim. Kéo hàng để đổi thứ tự trong Tùy chỉnh.
- Khi không có ảnh bìa, trình phát hiện nốt nhạc. Khi Đảo nghỉ, đồng hồ đi cùng trạng thái pin hoặc ngày.
- Âm lượng hiện ngay cả khi phát nhạc. Bộ trộn hiển thị tên ứng dụng như Microsoft Edge. Thanh độ sáng bỏ qua phản hồi cũ khi kéo.
- Mở hoặc chép ảnh vừa lưu. Tìm nhanh bằng Alt + Space hỗ trợ chọn và sửa chữ ngay trong dòng.
- Menu khay có các nhóm cài đặt. Agent mặc định tắt cả giao diện và dịch vụ nền. Xem README.vi.md để bật lại.

Cần kiểm tra thêm webcam, thao tác trên màn hình thật, bộ gõ tiếng Việt và hiệu năng dài hạn. Gói này chưa ký.

## Previous release · Pillfer 0.2.12

## Tiếng Việt

- Sửa lỗi mở Photo Booth trên Windows do gọi camera từ sai luồng (0x8001010E).
- Khi camera không mở được, chọn **Quyền camera** để xem cài đặt Windows. Nếu Windows chặn quyền, cho phép ứng dụng máy tính truy cập camera rồi quay lại chọn **Thử lại**.
- Đã kiểm thử bằng ảnh mẫu. Chưa xác minh với webcam vật lý.

## English

- Fixed a Photo Booth threading error on Windows (0x8001010E).
- If the camera fails to open, select **Camera permissions** to review Windows privacy settings. Allow desktop apps to access the camera if blocked, then select **Retry**.
- Tested with sample images. Physical webcam verification is pending.

Use pillfer-setup-x64.exe to install or pillfer-win-x64.exe to run directly. The binaries are unsigned. Check SHA256SUMS.txt before running.
