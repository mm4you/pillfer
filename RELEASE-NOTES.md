# Pillfer 0.2.16

## Tiếng Việt

- Bộ trộn đọc lại độ sáng khi mở bảng hoặc đổi màn hình, giữ mức âm lượng vừa đặt và bỏ phản hồi thuộc đầu ra cũ.
- Camera giữ ảnh tối đa hai phút sau khi rời bảng nếu lưu lỗi. Quay lại để chép ảnh hoặc thử lưu lại.
- Kệ file và danh sách tiện ích ghim có thêm thao tác bàn phím. Nhấn Esc để đóng QR và trở về nút QR trong Kệ file.
- Đổi Việt/Anh cập nhật cả thông báo đang hiện, gồm phản hồi Camera, chuyển loa và tiến độ cập nhật.
- Kính lỏng bỏ khung chụp nền không hợp lệ hoặc thuộc màn hình trước, rồi dùng nền dự phòng khi cần.

## English

- Mixer refreshes brightness when it opens or changes displays, preserves the volume you set and ignores feedback from a previous output.
- Camera keeps a photo for up to two minutes after you leave the panel if saving failed. Reopen Camera to copy the photo or retry the save.
- Added keyboard controls to File Shelf and pinned tools. Press Esc to close a QR code and return to the QR button in File Shelf.
- Switching between English and Vietnamese also updates visible messages, including Camera feedback, output changes and update progress.
- Liquid Glass discards invalid capture frames or frames from a previous display and uses the fallback background when needed.

Windows x64 preview with unsigned packages. Hands-on testing with a physical webcam, multiple displays and sustained GPU activity remains open.

## Previous preview · Pillfer 0.2.15

## Tiếng Việt

- Rê vào mép trái để hiện giọt độ sáng, mép phải để hiện giọt âm lượng. Lăn chuột mỗi nấc 5 điểm phần trăm.
- Giữa mép dưới hiện nhanh CPU, GPU và RAM. Giọt phụ tách ra và hòa vào Đảo bằng chuyển động lò xo và hình học chất lỏng, giữ nội dung chính.
- Tăng tốc đọc độ sáng laptop bằng WMI trực tiếp. Giữ nấc cuộn trong lúc đọc, hủy nấc chờ khi rời mép.

## English

- Hover at the left or right edge to reveal brightness or volume. Scroll in 5-percentage-point steps.
- Hover at the bottom centre for CPU, GPU and RAM. Spring-driven droplets separate from and merge back into the island, keeping the main content visible.
- Faster native WMI brightness reads. Wheel adjustments wait for the current brightness and are cancelled when leaving the edge.

Windows x64 preview. Physical brightness adjustment and hands-on desktop interaction still need verification.

# Previous preview · Pillfer 0.2.14

## Tiếng Việt

- Bấm chuột trái hoặc phải trên biểu tượng khay để mở cùng một bảng. Đã sửa lỗi bảng hiện nhưng cú bấm xuyên qua.
- Đảo khi rảnh hiển thị giờ và ngày tháng. Rê chuột để xem pin và công cụ đã ghim. Nút bánh răng mở trang Cài đặt chính.
- Bấm tên ứng dụng trong Âm lượng để bật hoặc tắt tiếng riêng. Hạn chế phản hồi cũ khi kéo độ sáng và đổi thiết bị.
- Nếu thu Đảo lúc ảnh đang lưu, bấm Mở ảnh trên thông báo sau khi lưu xong. Khi lưu lỗi, có thể quay lại Camera để thử lưu lại trong vòng hai phút.
- Hiển thị cảnh báo khi Windows từ chối phím tắt. Giảm số lần vẽ lại thông báo tĩnh.

## English

- Both mouse buttons open the same tray panel. Fixed clicks passing through its rows.
- The idle island shows the time and date. Hover for battery and pinned tools. The gear opens the settings overview.
- Click an app name in Mixer to toggle mute. Stale brightness and output changes are filtered while adjusting controls.
- Open a saved photo from the confirmation if you collapsed the island during saving. Failed saves can be retried in Camera for up to two minutes.
- Added shortcut registration warnings and reduced redraws for static notifications.

Windows x64 preview. Unsigned binaries. Physical webcam, live Vietnamese input and long-running stability checks are pending.

## Previous preview · Pillfer 0.2.13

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
